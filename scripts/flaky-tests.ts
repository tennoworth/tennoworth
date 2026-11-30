#!/usr/bin/env bun
// Names the browser tests that failed and then passed on Playwright's CI retry.
// The retry keeps a flake from costing a whole job re-run; this keeps it from
// going unnoticed. Reads the json report playwright.config.ts writes in CI,
// prints a warning annotation per flaky test, and lists them in the job summary.
//
//   bun scripts/flaky-tests.ts <report.json>
import { appendFileSync, existsSync, readFileSync } from "node:fs";

type Test = { projectName?: string; status?: string };
type Spec = { title?: string; file?: string; line?: number; tests?: Test[] };
type Suite = { title?: string; file?: string; specs?: Spec[]; suites?: Suite[] };

/** Every test the report marks flaky, as "file:line › describe › title [project]". */
export function flakyTests(report: { suites?: Suite[] }): string[] {
  const found: string[] = [];
  const walk = (suite: Suite, path: string[]) => {
    for (const spec of suite.specs ?? []) {
      for (const test of spec.tests ?? []) {
        if (test.status !== "flaky") continue;
        const where = spec.file ? `${spec.file}:${spec.line ?? 0}` : "";
        const name = [...path, spec.title ?? ""].filter(Boolean).join(" › ");
        found.push(`${where} › ${name} [${test.projectName ?? "?"}]`);
      }
    }
    for (const child of suite.suites ?? []) walk(child, [...path, child.title ?? ""]);
  };
  // A top-level suite is a spec file, whose title is the path already in `where`.
  for (const file of report.suites ?? []) walk(file, []);
  return found;
}

if (import.meta.main) {
  const path = process.argv[2];
  if (!path) {
    console.error("usage: bun scripts/flaky-tests.ts <playwright json report>");
    process.exit(2);
  }
  if (!existsSync(path)) {
    // The run stopped before Playwright wrote a report; its own failure says why.
    console.log(`no Playwright report at ${path}`);
    process.exit(0);
  }
  const flaky = flakyTests(JSON.parse(readFileSync(path, "utf8")));
  if (flaky.length === 0) {
    console.log("no flaky tests");
    process.exit(0);
  }
  for (const test of flaky) console.log(`::warning title=Flaky browser test::${test} failed, then passed on retry`);
  const summary = process.env.GITHUB_STEP_SUMMARY;
  if (summary) {
    appendFileSync(
      summary,
      `### Flaky browser tests (${flaky.length})\n\nFailed once, then passed on the CI retry:\n\n` +
        flaky.map(test => `- \`${test}\``).join("\n") + "\n",
    );
  }
}
