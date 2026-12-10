// The checkout the scripts run against, shared so each script does not work
// out the repository root, or read the git index, its own way.
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

/** The repository root, without a trailing separator. */
export const ROOT = resolve(import.meta.dir, '../..');

/** A file's text, by its path from the repository root. */
export const read = (rel: string) => readFileSync(join(ROOT, rel), 'utf8');

export function fail(message: string): never {
  console.error(`error: ${message}`);
  process.exit(1);
}

export const git = (args: string[]) => Bun.spawnSync(['git', ...args], { cwd: ROOT });

/** What a checkout receives, from the index rather than the working tree, so a
 *  file forced past .gitignore is seen and an unstaged edit is not. Exits 2,
 *  naming `tool`, outside a git checkout. */
export function gitIndex(tool: string) {
  const listed = git(['ls-files', '-z']);
  if (listed.exitCode !== 0) {
    console.error(`${tool}: git ls-files failed; run from a git checkout`);
    process.exit(2);
  }
  return {
    tracked: listed.stdout.toString().split('\0').filter(Boolean),
    /** The staged content of a tracked file, or null when git cannot show it. */
    content(path: string): string | null {
      const shown = git(['show', `:${path}`]);
      return shown.exitCode === 0 ? shown.stdout.toString() : null;
    },
  };
}
