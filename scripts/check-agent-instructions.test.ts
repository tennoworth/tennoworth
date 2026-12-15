import { expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

// Runs the real script --local against a scratch tree: only the maintainer
// home's knowledge-lint exit code varies, because the script's own contract is
// to fail whenever that lint fails.
const script = fileURLToPath(new URL('./check-agent-instructions.ts', import.meta.url));
const lib = fileURLToPath(new URL('./lib/repo.ts', import.meta.url));

function runLocal(lintExit: number): { status: number | null; stdout: string; stderr: string } {
  const root = mkdtempSync(join(tmpdir(), 'agent-instructions-'));
  try {
    mkdirSync(join(root, 'scripts', 'lib'), { recursive: true });
    cpSync(script, join(root, 'scripts', 'check-agent-instructions.ts'));
    cpSync(lib, join(root, 'scripts', 'lib', 'repo.ts'));
    writeFileSync(join(root, 'AGENTS.md'), '# test\n');
    const skill = join(root, '.planning', 'skills', 'demo');
    mkdirSync(skill, { recursive: true });
    writeFileSync(join(skill, 'SKILL.md'), '---\nname: demo\ndescription: demo skill\n---\n');
    const tools = join(root, '.planning', 'tools');
    mkdirSync(tools, { recursive: true });
    writeFileSync(
      join(tools, 'knowledge-lint.ts'),
      `console.${lintExit === 0 ? 'log' : 'error'}("fake lint output");\nprocess.exit(${lintExit});\n`,
    );
    const run = spawnSync(process.execPath, [join(root, 'scripts', 'check-agent-instructions.ts'), '--local'], {
      encoding: 'utf8',
    });
    return { status: run.status, stdout: run.stdout, stderr: run.stderr };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test('--local fails when the maintainer knowledge lint fails', () => {
  const run = runLocal(1);
  expect(run.status).toBe(1);
  expect(run.stderr).toContain('knowledge-lint');
  expect(run.stderr).toContain('fake lint output');
});

test('--local passes and prints the knowledge lint result when it passes', () => {
  const run = runLocal(0);
  expect(run.status).toBe(0);
  expect(run.stdout).toContain('fake lint output');
  expect(run.stdout).toContain('check-agent-instructions --local: ok (1 installed skills');
});
