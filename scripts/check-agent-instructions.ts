#!/usr/bin/env bun
// Gate for the agent instruction files. They are tracked policy with no
// compiler behind them, so the failures worth catching mechanically are the
// ones that rot silently: a link to a file that moved or was never committed,
// and a per-domain file that nothing links to any more.
//
// WHAT IT VALIDATES, AND AGAINST WHAT
//   File list, file contents and byte sizes all come from the git index
//   (`git ls-files`, `git show :<path>`), so this checks what a checkout would
//   actually receive. An unstaged edit is invisible here on purpose - that is
//   what makes it a publication check rather than an editor lint. A link is
//   only satisfied by a *tracked* target, so an untracked file cannot make a
//   link that would break in a clean checkout look healthy.
//
// WHAT IT DOES NOT CHECK
//   * `#fragments` are not resolved against headings.
//   * Backticked text is a path only when it ends in a source extension and
//     has no glob, placeholder or scheme. These files name commands, globs,
//     URLs, environment variables and placeholders in backticks, and reading
//     those as paths produces false failures. The files abbreviate paths
//     from context (`ui/Rich.svelte` in the frontend file), so a path matches
//     when a tracked path ends with it, or when Git ignores it (a generated or
//     machine-local file). A bare name must be a tracked file's name, and one
//     shared by several files needs a copy under the naming file's directory.
//     The ignore escape reads .gitignore files and local excludes, so a
//     machine-local exclude can pass a path here that CI fails.
//     Served (`/x.json`) and home (`~/...`) paths are runtime locations, and
//     RUNTIME_NAMES lists the data files named in prose that no checkout has.
//   * Content is not checked for semantic preservation, correct scope, or
//     privacy.
//
// Link syntax understood: inline `[text](path)` and reference definitions
// `[label]: path`, with an optional title, outside fenced code blocks.
//
// Usage: bun scripts/check-agent-instructions.ts   (from the repository root)
import { dirname, posix, resolve } from "node:path";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { ROOT, git, gitIndex } from "./lib/repo";

// The root sat at 24.5 KB before this restructuring and 16 KB after it, so warn
// with headroom rather than on every run - an always-on warning gets ignored.
const WARN_BYTES = 20_000;
const ROOT_FILE = "AGENTS.md";

// Files the instructions name that no checkout carries, each for a reason.
const RUNTIME_NAMES = new Set([
  "ExportWeapons_en.json", // a DE public export manifest
  "item-art-sources.json", // written beside market.json by a live pipeline build
  "market-home.json", // a published snapshot (gitignored under frontend/public)
  "market-public.json", // a published snapshot (gitignored under frontend/public)
  "knowledge/INDEX.md", // the maintainer home, outside this repository
]);
const SOURCE_EXT = /\.(rs|ts|js|mjs|svelte|json|toml|ya?ml|sh|py|md|css|html|ps1|sql|lock|service|timer|path)$/;

if (process.argv.slice(2).includes("--local")) {
  checkLocal();
  process.exit(0);
}
if (process.argv.length > 2) {
  console.error("Usage: bun scripts/check-agent-instructions.ts [--local]");
  process.exit(2);
}

function checkLocal() {
  if (process.argv.length !== 3) {
    console.error("Usage: bun scripts/check-agent-instructions.ts --local");
    process.exit(2);
  }
  const errors: string[] = [];
  let count = 0;
  // Takes the file's directory with the platform's path rules: skill files live
  // outside the repository and arrive as absolute, possibly backslashed, paths.
  const checkLinks = (file: string, dir: string, text: string) => {
    for (const target of linksIn(text)) {
      if (/^[a-z][a-z0-9+.-]*:/i.test(target) || target.startsWith("#")) continue;
      const path = resolve(dir, target.split("#")[0]);
      if (!existsSync(path)) errors.push(`${file}: missing reference ${target}`);
    }
  };
  if (!existsSync(resolve(ROOT, ROOT_FILE))) {
    errors.push("AGENTS.md is missing");
  } else {
    checkLinks(ROOT_FILE, ROOT, readFileSync(resolve(ROOT, ROOT_FILE), "utf8"));
  }
  // The maintainer home sits beside the main checkout's .git, so every worktree
  // resolves the same one; a fresh clone simply has none.
  const commonDir = git(["rev-parse", "--path-format=absolute", "--git-common-dir"]).stdout.toString().trim();
  const planning = resolve(commonDir || resolve(ROOT, ".git"), "..", ".planning");
  const skills = resolve(planning, "skills");
  if (existsSync(skills)) {
    for (const entry of readdirSync(skills, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      const file = resolve(skills, entry.name, "SKILL.md");
      if (!existsSync(file)) {
        errors.push(`${file}: missing entrypoint`);
        continue;
      }
      count++;
      const text = readFileSync(file, "utf8");
      const frontmatter = /^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/.exec(text);
      try {
        const data = frontmatter ? Bun.YAML.parse(frontmatter[1]) as Record<string, unknown> : null;
        if (!data || data.name !== entry.name || !/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(entry.name)
          || typeof data.description !== "string" || !data.description.trim()) {
          errors.push(`${file}: expected matching name and nonempty description`);
        }
      } catch {
        errors.push(`${file}: malformed YAML frontmatter`);
      }
      checkLinks(file, dirname(file), text);
    }
  }
  // The maintainer home's knowledge wiki is linted the same way when it exists;
  // a contributor checkout has no tools/ there and skips it.
  const knowledgeLint = resolve(planning, "tools", "knowledge-lint.ts");
  if (existsSync(knowledgeLint)) {
    const run = Bun.spawnSync(["bun", knowledgeLint], { stdout: "pipe", stderr: "pipe" });
    const output = `${run.stdout.toString()}${run.stderr.toString()}`.trim();
    if (run.exitCode !== 0) {
      errors.push(`knowledge-lint (${knowledgeLint}) failed:\n${output}`);
    } else if (output) {
      console.log(output);
    }
  }
  const adapter = resolve(ROOT, "opencode.json");
  if (existsSync(adapter)) {
    try {
      const data = JSON.parse(readFileSync(adapter, "utf8"));
      if (data.instructions !== undefined && (!Array.isArray(data.instructions)
        || data.instructions.some((path: unknown) => typeof path !== "string"))) {
        errors.push("opencode.json: instructions must be an array of paths");
      } else {
        for (const target of data.instructions ?? []) {
          if (/^https?:\/\//.test(target)) continue;
          if (!existsSync(resolve(ROOT, target))) {
            errors.push(`opencode.json: missing instruction target ${target}`);
          }
        }
      }
    } catch {
      errors.push("opencode.json: malformed configuration");
    }
  }
  if (errors.length) {
    console.error(errors.join("\n"));
    process.exit(1);
  }
  console.log(`check-agent-instructions --local: ok (${count} installed skills; ${existsSync(adapter) ? "OpenCode adapter checked" : "no local adapter"}).`);
  if (!count) console.log(`No skills in ${skills}; a clean clone has no maintainer home.`);
  console.log("This validates files and references, not automatic discovery by a tool.");
}

const problems: string[] = [];

const index = gitIndex("check-agent-instructions");
const tracked = new Set(index.tracked);

const isInstructionFile = (path: string) => posix.basename(path) === "AGENTS.md";

// Git tracks files, not directories, so a link to a directory has to be
// accepted when that directory contains tracked files - GitHub renders it.
const trackedDirs = new Set<string>();
for (const path of tracked) {
  for (let dir = posix.dirname(path); dir !== "." && dir !== "/"; dir = posix.dirname(dir)) {
    trackedDirs.add(dir);
  }
}
const resolvesToTrackedPath = (path: string) => tracked.has(path) || trackedDirs.has(path);

if (!tracked.has(ROOT_FILE)) {
  console.error(`check-agent-instructions: ${ROOT_FILE} is not tracked; nothing to check`);
  process.exit(2);
}

const instructionFiles = [...tracked].filter(isInstructionFile).sort();

function stripFences(text: string): string {
  const kept: string[] = [];
  let fenced = false;
  for (const line of text.split("\n")) {
    if (/^\s*(```|~~~)/.test(line)) {
      fenced = !fenced;
      continue;
    }
    if (!fenced) kept.push(line);
  }
  return kept.join("\n");
}

function linksIn(text: string): string[] {
  const body = stripFences(text);
  const found: string[] = [];
  for (const match of body.matchAll(/^\s*\[[^\]]+\]:\s*<?([^)\s>]+)>?/gm)) found.push(match[1]);
  for (const match of body.matchAll(/\]\(\s*<?([^)\s>]+)>?/g)) found.push(match[1]);
  return found;
}

// A scheme, a bare fragment, or a rooted path is not a reference to a file in
// this repository.
const isExternal = (target: string) =>
  /^[a-z][a-z0-9+.-]*:/i.test(target) || target.startsWith("#") || target.startsWith("/");

const resolveFrom = (file: string, target: string) =>
  posix.normalize(
    posix.join(posix.dirname(file), target.split("#")[0].replace(/\/+$/, "")),
  );

const contents = new Map<string, string>();
for (const file of instructionFiles) {
  const content = index.content(file);
  if (content === null) {
    problems.push(`${file} is tracked but unreadable from the index`);
    continue;
  }
  contents.set(file, content);
}

// 1. Every relative link resolves to a tracked file or directory.
for (const [file, content] of contents) {
  for (const raw of linksIn(content)) {
    if (isExternal(raw)) continue;
    const resolved = resolveFrom(file, raw);
    if (!resolvesToTrackedPath(resolved)) {
      problems.push(`${file} links to ${raw} - ${resolved} is not tracked`);
    }
  }
}

// 2. Every backticked source path names a file a checkout has, so a moved or
//    renamed module cannot leave its old path behind in the instructions.
const byName = new Map<string, string[]>();
for (const path of tracked) {
  const name = posix.basename(path);
  byName.set(name, [...(byName.get(name) ?? []), path]);
}
// A bare name shared by several files must have one beside or under the file
// naming it; a unique name passes wherever it lives.
const namesATrackedFile = (file: string, name: string) => {
  const matches = byName.get(name) ?? [];
  if (matches.length <= 1) return matches.length === 1;
  const dir = posix.dirname(file);
  return dir === "." || matches.some((path) => path.startsWith(`${dir}/`));
};
const endsATrackedPath = (token: string) =>
  [...tracked].some((path) => path === token || path.endsWith(`/${token}`));
const isIgnored = (path: string) =>
  git(["check-ignore", "-q", "--no-index", "--", path]).exitCode === 0;
for (const [file, content] of contents) {
  // A span holding a command is checked word by word, so a renamed script
  // cannot leave a stale invocation behind.
  const words = [...stripFences(content).matchAll(/`([^`\n]+)`/g)].flatMap((span) => span[1].split(/\s+/));
  for (const word of words) {
    const token = word.replace(/:\d+(-\d+)?$/, "").replace(/^\.\//, "");
    // A bare extension (`.timer`) names a kind of file, not a file.
    // `%APPDATA%\...` and `$XDG_...` are runtime locations on each platform.
    if (!SOURCE_EXT.test(token) || /[*<>{}$|%\\]/.test(token) || /^\.\w+$/.test(token)) continue;
    if (isExternal(token) || token.startsWith("~") || RUNTIME_NAMES.has(token)) continue;
    const fromFile = posix.normalize(posix.join(posix.dirname(file), token));
    const fromRoot = posix.normalize(token);
    const found = token.includes("/")
      ? tracked.has(fromFile) || endsATrackedPath(fromRoot) || isIgnored(fromFile) || isIgnored(fromRoot)
      : namesATrackedFile(file, token) || isIgnored(fromFile);
    if (found) continue;
    const shared = !token.includes("/") && (byName.get(token)?.length ?? 0) > 1;
    const problem = shared
      ? `${file} names \`${word}\` - several files have that name and none is under ${posix.dirname(file)}/; qualify it`
      : `${file} names \`${word}\` - no tracked or ignored file at that path`;
    if (!problems.includes(problem)) problems.push(problem);
  }
}

// 3. Every instruction file is reachable from the root by following links, so a
//    file cannot be added without becoming discoverable from the router chain.
const reachable = new Set<string>([ROOT_FILE]);
const queue = [ROOT_FILE];
while (queue.length > 0) {
  const current = queue.shift() as string;
  for (const raw of linksIn(contents.get(current) ?? "")) {
    if (isExternal(raw)) continue;
    const target = resolveFrom(current, raw);
    if (isInstructionFile(target) && target !== current && !reachable.has(target)) {
      reachable.add(target);
      queue.push(target);
    }
  }
}
for (const file of instructionFiles) {
  if (!reachable.has(file)) {
    problems.push(`${file} is not reachable from ${ROOT_FILE} by following links`);
  }
}

// 4. Size is telemetry, not a gate: a hard limit rewards compressed prose and
//    arbitrary rewrapping, which is the opposite of the intent.
const sizes: string[] = [];
let total = 0;
for (const [file, content] of contents) {
  const bytes = Buffer.byteLength(content);
  total += bytes;
  sizes.push(`${bytes.toString().padStart(6)}  ${file}`);
  if (bytes > WARN_BYTES) {
    console.warn(`warning: ${file} is ${bytes} bytes; consider whether it still has one focus`);
  }
}
sizes.sort();
console.log(sizes.join("\n"));
console.log(`${total.toString().padStart(6)}  total (${contents.size} files, from the git index)`);

if (problems.length > 0) {
  console.error("");
  for (const problem of problems) console.error(`  ${problem}`);
  console.error(`\ncheck-agent-instructions: ${problems.length} problem(s)`);
  process.exit(1);
}

console.log("\ncheck-agent-instructions: ok");
