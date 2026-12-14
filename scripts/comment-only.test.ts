import { expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { classifyDiff, isCommentOnlyFile } from './comment-only';

const commentOnly = (path: string, before: string, after: string) => isCommentOnlyFile(path, before, after);

test('Rust comments only: doc, line, nested block, trailing, raw strings and chars stay intact', () => {
  const base = [
    '//! module doc',
    '/// Doc comment',
    'pub const N: usize = 2; // trailing',
    '/* outer /* inner */ still comment */',
    'pub fn f<\'a>(s: &\'a str) -> char {',
    '    let raw = r#"// not a comment /* nor this */"#;',
    '    let plain = "// string";',
    "    let _ = '\\''; // char",
    '    _ = s; raw.len() + plain.len();',
    "    '/'",
    '}',
    '',
  ].join('\n');
  const edited = [
    '//! module doc rewritten',
    '/// Doc comment reflowed',
    'pub const N: usize = 2; // gone',
    '',
    'pub fn f<\'a>(s: &\'a str) -> char {',
    '    let raw = r#"// not a comment /* nor this */"#;',
    '    let plain = "// string";',
    "    let _ = '\\'';",
    '    _ = s; raw.len() + plain.len();',
    "    '/'",
    '}',
    '',
  ].join('\n');
  expect(commentOnly('rust/x.rs', base, edited)).toBe(true);
  // A change in the raw string, plain string, or code line is not a comment.
  expect(commentOnly('rust/x.rs', base, base.replace('// not a comment', '// changed'))).toBe(false);
  expect(commentOnly('rust/x.rs', base, base.replace('"// string"', '"// changed"'))).toBe(false);
  expect(commentOnly('rust/x.rs', base, base.replace('let _ = \'\\\'\';', 'let _ = \'x\';'))).toBe(false);
  expect(commentOnly('rust/x.rs', base, base.replace('N: usize = 2', 'N: usize = 3'))).toBe(false);
});

test('JS/TS comments only, with templates, regexes, and division handled safely', () => {
  const base = [
    '// line comment',
    '/** block comment */',
    'const t = `// not a comment ${1 + 2} /* not this */`;',
    'const r = /[/*]/g;',
    'const q = /a\\//;',
    'const d = a / b; // trailing comment',
    "const s = '// string';",
    'export { t, r, q, d, s };',
    '',
  ].join('\n');
  const edited = [
    '// line comment reflowed',
    '',
    'const t = `// not a comment ${1 + 2} /* not this */`;',
    'const r = /[/*]/g;',
    'const q = /a\\//;',
    'const d = a / b;',
    "const s = '// string';",
    'export { t, r, q, d, s };',
    '',
  ].join('\n');
  expect(commentOnly('frontend/x.ts', base, edited)).toBe(true);
  expect(commentOnly('frontend/x.ts', base, base.replace('/[/*]/g', '/[/*]+/g'))).toBe(false);
  expect(commentOnly('frontend/x.ts', base, base.replace('a / b', 'a / c'))).toBe(false);
  expect(commentOnly('frontend/x.ts', base, base.replace('/* not this */', '/* changed */'))).toBe(false);
  expect(commentOnly('frontend/x.ts', base, base.replace('// string', '// changed'))).toBe(false);
  expect(commentOnly('frontend/x.ts', base, base.replace('1 + 2', '1 + 3'))).toBe(false);
});

test('Svelte comments in script, style and markup', () => {
  const base = [
    '<script lang="ts">',
    '  // script comment',
    '  let x = $state(1);',
    '</script>',
    '',
    '<!-- markup comment -->',
    '<p>{x}</p>',
    '<style>',
    '  /* style comment */',
    '  p { color: red; }',
    '</style>',
    '',
  ].join('\n');
  const edited = [
    '<script lang="ts">',
    '  // reflowed script comment',
    '  let x = $state(1);',
    '</script>',
    '',
    '<!-- markup comment reflowed -->',
    '<p>{x}</p>',
    '<style>',
    '  /* reflowed style comment */',
    '  p { color: red; }',
    '</style>',
    '',
  ].join('\n');
  expect(commentOnly('frontend/src/App.svelte', base, edited)).toBe(true);
  expect(commentOnly('frontend/src/App.svelte', base, base.replace('$state(1)', '$state(2)'))).toBe(false);
  expect(commentOnly('frontend/src/App.svelte', base, base.replace('color: red', 'color: blue'))).toBe(false);
  // A commented-out script tag is markup, not a script block.
  const commented = '<script>\n// one\n</script>\n<!-- <script>not code</script> -->\n';
  expect(commentOnly('frontend/src/App.svelte', commented, '<script>\n// two\n</script>\n<!-- changed -->\n')).toBe(true);
});

test('CSS, JSONC, TOML, YAML and unit/Caddy/gitignore files', () => {
  expect(commentOnly('frontend/a.css', '/* a */\np { content: "/* x */"; }\n', '/* b */\np { content: "/* x */"; }\n')).toBe(true);
  expect(commentOnly('frontend/a.css', 'p { content: "/* x */"; }\n', 'p { content: "/* changed */"; }\n')).toBe(false);

  expect(commentOnly('deploy/cloudflare-web/wrangler.jsonc', '// a\n{ "name": "x" }\n', '{ "name": "x" } // b\n')).toBe(true);
  expect(commentOnly('deploy/cloudflare-web/wrangler.jsonc', '{ "name": "x" }\n', '{ "name": "y" }\n')).toBe(false);

  const toml = '# top\nname = "x" # trailing\nmulti = """\n# data\n"""\n';
  expect(commentOnly('rust/Cargo.toml', toml, 'name = "x"\nmulti = """\n# data\n"""\n')).toBe(true);
  expect(commentOnly('rust/Cargo.toml', toml, 'name = "y"\nmulti = """\n# data\n"""\n')).toBe(false);
  expect(commentOnly('rust/Cargo.toml', toml, toml.replace('# data', '# changed'))).toBe(false);

  const yaml = 'key: value # note\nquoted: "# not a comment"\nblock: |\n  # data\n  line\n';
  expect(commentOnly('a.yml', yaml, 'key: value\nquoted: "# not a comment"\nblock: |\n  # data\n  line\n')).toBe(true);
  expect(commentOnly('a.yml', yaml, yaml.replace('key: value', 'key: other'))).toBe(false);
  expect(commentOnly('a.yml', yaml, yaml.replace('# data', '# changed'))).toBe(false);
  expect(commentOnly('a.yml', yaml, yaml.replace('  line', '    line'))).toBe(false);

  const unit = '# header\n; second\n[Service]\nExecStart=/bin/true\n';
  expect(commentOnly('deploy/systemd/x.service', unit, '[Service]\nExecStart=/bin/true\n')).toBe(true);
  expect(commentOnly('deploy/systemd/x.service', unit, unit.replace('/bin/true', '/bin/false'))).toBe(false);

  const caddy = '# comment\n:8080 {\n  respond "a # b"\n}\n';
  expect(commentOnly('deploy/caddy/Caddyfile', caddy, ':8080 {\n  respond "a # b"\n}\n')).toBe(true);
  expect(commentOnly('deploy/caddy/Caddyfile', caddy, caddy.replace('a # b', 'a # c'))).toBe(false);

  const ignore = '# comment\n/node_modules/\n\\#literal\n';
  expect(commentOnly('.gitignore', ignore, '/node_modules/\n\\#literal\n')).toBe(true);
  expect(commentOnly('.gitignore', ignore, '/node_modules/\n/dist/\n\\#literal\n')).toBe(false);
});

test('shell comments, expansions, quotes, shebangs and heredocs', () => {
  const base = [
    '#!/usr/bin/env bash',
    '# header',
    'set -euo pipefail',
    'echo $# "a # b" \'c # d\' foo#bar',
    'value="$(printf \'%s\' "$1" \\',
    '  | tr -d \'"\')" # trailing',
    'cat <<EOF',
    '# data',
    'EOF',
    '',
  ].join('\n');
  const edited = [
    '#!/usr/bin/env bash',
    '# changed header',
    'set -euo pipefail',
    'echo $# "a # b" \'c # d\' foo#bar',
    'value="$(printf \'%s\' "$1" \\',
    '  | tr -d \'"\')"',
    'cat <<EOF',
    '# data',
    'EOF',
    '',
  ].join('\n');
  expect(commentOnly('deploy/bin/x.sh', base, edited)).toBe(true);
  // The shebang is code, not a comment.
  expect(commentOnly('deploy/bin/x.sh', base, base.replace('#!/usr/bin/env bash', '#!/bin/sh'))).toBe(false);
  // `$#` and `foo#bar` are not comments.
  expect(commentOnly('deploy/bin/x.sh', base, base.replace('echo $#', 'echo $1'))).toBe(false);
  expect(commentOnly('deploy/bin/x.sh', base, base.replace('foo#bar', 'foo#baz'))).toBe(false);
  // Heredoc content is data; changing it is not a comment-only change.
  expect(commentOnly('deploy/bin/x.sh', base, base.replace('# data', '# changed'))).toBe(false);
  // A here-string is not a heredoc.
  expect(commentOnly('deploy/bin/x.sh', 'cat <<<"$x" # c\n', 'cat <<<"$x"\n')).toBe(true);
  // A comment inside command substitution is still a comment.
  expect(commentOnly('deploy/bin/x.sh', 'x="$(echo a # c\n)"\n', 'x="$(echo a\n)"\n')).toBe(true);
});

test('unsupported files and line-ending changes fail closed', () => {
  expect(commentOnly('docs/ci.md', '# a\n', '# b\n')).toBe(false);
  expect(commentOnly('frontend/public/market.json', '{}\n', '{}\n')).toBe(false);
  expect(commentOnly('bin/tool', '#!/bin/sh\n# a\n', '#!/bin/sh\n# b\n')).toBe(false);
  expect(commentOnly('rust/x.rs', '// a\nfn f() {}\n', '// a\r\nfn f() {}\r\n')).toBe(false);
  expect(commentOnly('rust/x.rs', 'fn f() {}\n', 'fn f() {}\n')).toBe(true);
});

function git(dir: string, ...args: string[]) {
  const result = spawnSync('git', ['-C', dir, ...args], { encoding: 'utf8' });
  if (result.status !== 0) throw new Error(`${args.join(' ')}: ${result.stderr}`);
  return result.stdout;
}

function makeRepo(files: Record<string, string>) {
  const dir = mkdtempSync(join(tmpdir(), 'comment-only-'));
  git(dir, 'init', '-q');
  git(dir, 'config', 'user.email', 'test@example.com');
  git(dir, 'config', 'user.name', 'Test');
  for (const [path, content] of Object.entries(files)) {
    const full = join(dir, path);
    const parent = full.slice(0, full.lastIndexOf('/'));
    mkdirSync(parent, { recursive: true });
    writeFileSync(full, content);
  }
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', 'base');
  return dir;
}

function commitAll(dir: string, message: string) {
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', message);
}

test('classifyDiff accepts comment-only modifications and rejects code, adds, deletes, renames and modes', () => {
  const dir = makeRepo({ 'rust/a.rs': '// a\npub fn f() {}\n', 'README.md': 'readme\n' });
  try {
    writeFileSync(join(dir, 'rust/a.rs'), '// b\npub fn f() {}\n');
    commitAll(dir, 'comments');
    expect(classifyDiff(dir, 'HEAD~1', 'HEAD').commentOnly).toBe(true);

    writeFileSync(join(dir, 'rust/a.rs'), '// b\npub fn g() {}\n');
    commitAll(dir, 'code');
    expect(classifyDiff(dir, 'HEAD~1', 'HEAD').commentOnly).toBe(false);

    writeFileSync(join(dir, 'rust/new.rs'), '// new\n');
    commitAll(dir, 'added');
    expect(classifyDiff(dir, 'HEAD~1', 'HEAD').commentOnly).toBe(false);

    renameSync(join(dir, 'rust/new.rs'), join(dir, 'rust/renamed.rs'));
    commitAll(dir, 'rename');
    expect(classifyDiff(dir, 'HEAD~1', 'HEAD').commentOnly).toBe(false);

    chmodSync(join(dir, 'rust/a.rs'), 0o755);
    commitAll(dir, 'mode');
    expect(classifyDiff(dir, 'HEAD~1', 'HEAD').commentOnly).toBe(false);

    // Same commit has no diff to fast-path.
    expect(classifyDiff(dir, 'HEAD', 'HEAD').commentOnly).toBe(false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('binary content and unsupported files fail closed in classifyDiff', () => {
  const dir = makeRepo({ 'frontend/a.ts': '// a\nconst x = 1;\n' });
  try {
    writeFileSync(join(dir, 'frontend/a.ts'), Buffer.from([0x2f, 0x2f, 0x20, 0x00, 0x0a]));
    commitAll(dir, 'binary');
    expect(classifyDiff(dir, 'HEAD~1', 'HEAD').commentOnly).toBe(false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the CLI fetches base and head when the checkout has only the merge commit', () => {
  const source = makeRepo({ 'rust/a.rs': '// a\npub fn f() {}\n' });
  const other = mkdtempSync(join(tmpdir(), 'comment-only-shallow-'));
  try {
    writeFileSync(join(source, 'rust/a.rs'), '// b\npub fn f() {}\n');
    commitAll(source, 'comments');
    const base = git(source, 'rev-parse', 'HEAD~1').trim();
    const head = git(source, 'rev-parse', 'HEAD').trim();
    spawnSync('git', ['-C', other, 'init', '-q']);
    spawnSync('git', ['-C', other, 'remote', 'add', 'origin', source]);
    const script = fileURLToPath(new URL('./comment-only.ts', import.meta.url));
    const result = spawnSync('bun', [script, base, head], { cwd: other, encoding: 'utf8' });
    expect(result.status).toBe(0);
    expect(result.stdout.trim()).toBe('true');
  } finally {
    rmSync(source, { recursive: true, force: true });
    rmSync(other, { recursive: true, force: true });
  }
});

test('the CLI reads the diff without fetching when both commits are present', () => {
  const dir = makeRepo({ 'rust/a.rs': '// a\npub fn f() {}\n' });
  try {
    writeFileSync(join(dir, 'rust/a.rs'), '// b\npub fn f() {}\n');
    commitAll(dir, 'comments');
    const script = fileURLToPath(new URL('./comment-only.ts', import.meta.url));
    const ok = spawnSync('bun', [script, 'HEAD~1', 'HEAD'], { cwd: dir, encoding: 'utf8' });
    expect(ok.status).toBe(0);
    expect(ok.stdout.trim()).toBe('true');
    writeFileSync(join(dir, 'rust/a.rs'), '// b\npub fn g() {}\n');
    commitAll(dir, 'code');
    const no = spawnSync('bun', [script, 'HEAD~1', 'HEAD'], { cwd: dir, encoding: 'utf8' });
    expect(no.status).toBe(0);
    expect(no.stdout.trim()).toBe('false');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
