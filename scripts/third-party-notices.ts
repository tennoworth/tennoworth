#!/usr/bin/env bun
// Writes the third-party notices the desktop app ships with: every Rust crate
// in the binary with its licence text (cargo-about, configured in
// rust/about.toml), the native libraries the platform bundles with their
// packaged copyright files, and the bundled OCR model.
//
// Usage:
//   bun scripts/third-party-notices.ts --out <file>
//     [--vcpkg-share <installed/<triplet>/share>]   Windows: statically linked ports
//     [--debian-libs <AppImage usr/lib>]            Linux: shared objects the AppImage bundles
//     [--appimage-runtime <runtime file>]           Linux: the runtime the AppImage starts with
//
// The release build runs it; cargo-about must be on PATH as `cargo about`.

import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';

const ROOT = resolve(import.meta.dir, '..');
const RULE = '='.repeat(80);
const LINE = '-'.repeat(80);

export interface NativeNotice { name: string; text: string }

/** vcpkg's own helper ports configure builds and ship nothing. */
export function vcpkgNotices(share: string): NativeNotice[] {
  return readdirSync(share)
    .filter((port) => !port.startsWith('vcpkg-') && existsSync(join(share, port, 'copyright')))
    .sort()
    .map((port) => ({ name: port, text: readFileSync(join(share, port, 'copyright'), 'utf8') }));
}

function sharedObjects(dir: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    const info = statSync(path);
    if (info.isDirectory()) sharedObjects(path, out);
    else if (/\.so(\.\d+)*$/.test(name)) out.push(path);
  }
  return out;
}

/** The Debian package that installed a library of this file name, if any. */
function debianOwner(file: string): string | null {
  const found = Bun.spawnSync(['dpkg', '-S', `*/${file}`], { stderr: 'ignore' });
  if (found.exitCode !== 0) return null;
  // `pkg: path`, or `pkgA, pkgB: path` when several packages ship it.
  const owner = found.stdout.toString().split('\n')[0]?.split(':')[0]?.split(',')[0]?.trim();
  return owner || null;
}

/** The source package and exact version a binary package was built from. */
function debianSource(pkg: string): string | null {
  // One record per installed architecture; they are the same source.
  const found = Bun.spawnSync(['dpkg-query', '-W', '-f=${source:Package} ${source:Version}\n', pkg], { stderr: 'ignore' });
  const source = found.exitCode === 0 ? found.stdout.toString().split('\n')[0]?.trim() : '';
  return source || null;
}

/** One notice per Debian package that supplied a bundled library, from the
 *  package's own copyright file, then once each the full licence texts those
 *  files point at in common-licenses: Debian keeps the GPL and LGPL texts
 *  there instead of in each copyright file, and other distributions have no
 *  such directory. `owner` and the directories are injectable for tests. */
export function debianNotices(
  libs: string, owner = debianOwner, docs = '/usr/share/doc', common = '/usr/share/common-licenses', source = debianSource,
): { notices: NativeNotice[]; licences: NativeNotice[]; sources: string[]; unowned: string[]; unsourced: string[]; missingTexts: string[] } {
  const packages = new Set<string>();
  const unowned: string[] = [];
  for (const path of sharedObjects(libs)) {
    const pkg = owner(basename(path));
    if (pkg) packages.add(pkg);
    else unowned.push(path.slice(libs.length + 1));
  }
  const notices: NativeNotice[] = [];
  for (const pkg of [...packages].sort()) {
    const copyright = join(docs, pkg, 'copyright');
    if (existsSync(copyright)) notices.push({ name: pkg, text: readFileSync(copyright, 'utf8') });
    else unowned.push(`${pkg} (no ${copyright})`);
  }
  const named = new Set(notices.flatMap((n) => [...n.text.matchAll(/common-licenses\/([\w.+-]+)/g)].map((m) => m[1]!.replace(/[.,]$/, ''))));
  // GPL and LGPL are links to GPL-3 and LGPL-3: one text per file behind them.
  const seen = new Set<string>();
  const licences: NativeNotice[] = [];
  const missingTexts: string[] = [];
  for (const name of [...named].sort()) {
    const path = join(common, name);
    if (!existsSync(path) || !statSync(path).isFile()) {
      missingTexts.push(`common-licenses/${name}`);
      continue;
    }
    const real = realpathSync(path);
    if (seen.has(real)) continue;
    seen.add(real);
    licences.push({ name, text: readFileSync(path, 'utf8') });
  }
  const found = new Set<string>();
  const unsourced: string[] = [];
  for (const { name } of notices) {
    const s = source(name);
    if (s) found.add(s);
    else unsourced.push(name);
  }
  return { notices, licences, sources: [...found].sort(), unowned, unsourced, missingTexts };
}

function crateNotices(): string {
  // To a file: under PowerShell cargo-about refuses a redirected stdout.
  const dir = mkdtempSync(join(tmpdir(), 'notices-'));
  const out = join(dir, 'crates.txt');
  try {
    const about = Bun.spawnSync(
      ['cargo', 'about', 'generate', '--locked', '-m', 'tennoworth-desktop/Cargo.toml', '-c', 'about.toml', 'about.hbs', '-o', out],
      { cwd: join(ROOT, 'rust'), stdout: 'inherit', stderr: 'inherit' },
    );
    // Its own output above says why: a licence outside rust/about.toml, or a
    // crate it could not fetch.
    if (about.exitCode !== 0) throw new Error('cargo about generate failed');
    return readFileSync(out, 'utf8');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

// The standard library is compiled into the binary but is no crate cargo
// metadata lists.
const STD = `\n${'-'.repeat(80)}\nThe Rust standard library (core, alloc, std)\n
Licensed under the MIT License or the Apache License 2.0, at your option; both
texts are above. Copyright the Rust Project Developers.
`;

export function nativeSection(title: string, notices: NativeNotice[]): string {
  if (notices.length === 0) return '';
  const body = notices.map((n) => `\n${LINE}\n${n.name}\n\n${n.text.trimEnd()}\n`).join('');
  return `\n${RULE}\n${title}\n${RULE}\n${body}`;
}

/** The LGPL asks for the source of the libraries it covers, or a written
 *  offer of it, to travel with them. These are unmodified Ubuntu packages. */
export function sourceOffer(sources: string[]): string {
  if (sources.length === 0) return '';
  const lines = sources.map((s) => {
    const [name, version] = s.split(' ');
    return `  ${s}\n    https://launchpad.net/ubuntu/+source/${name}/${version}`;
  });
  return `\n${RULE}\nSource code for the native libraries\n${RULE}\n
The native libraries above are built from unmodified Ubuntu source packages;
bundling only set their library search path (RUNPATH). The complete
corresponding source of each, at the exact version bundled, is published by
Ubuntu at the address beside it. For at least three years after this release
the TennoWorth maintainers will also provide that source to anyone who asks
through https://github.com/tennoworth/tennoworth/issues, for no more than the
cost of providing it.

${lines.join('\n')}
`;
}

/** The AppImage runtime states its own components (libfuse among them) in its
 *  binary; take that statement from the exact runtime file that ships. */
export function runtimeNotice(runtime: Uint8Array, lgplAbove: boolean): string | null {
  const text = new TextDecoder('latin1').decode(runtime);
  const found = /This executable contains code from[\s\S]*?how to obtain and build the source code/.exec(text);
  if (!found) return null;
  // `continuous` moves; the binary names the revision it was built from.
  const commit = /https:\/\/github\.com\/AppImage\/type2-runtime\/commit\/[0-9a-f]+/.exec(text)?.[0];
  const lgpl = lgplAbove
    ? 'whose full text is above'
    : 'https://www.gnu.org/licenses/old-licenses/lgpl-2.1.txt';
  return `\n${RULE}\nAppImage runtime\n${RULE}\n
The AppImage starts through AppImage's type2 runtime, built from
${commit ?? 'https://github.com/AppImage/type2-runtime'}. Its own statement:

${found[0].split('\n').map((l) => l.trimEnd()).join('\n')}

libfuse is licensed under the GNU Lesser General Public License 2.1 (${lgpl}).
`;
}

/** What --debian-libs adds to the notices, or why the release must stop: a
 *  bundled library without its notice, or without a source to offer. */
export function debianSection(result: ReturnType<typeof debianNotices>): { text: string; errors: string[]; warnings: string[] } {
  const errors = [
    ...result.unowned.map((path) => `${path}: no Debian copyright file found`),
    ...result.unsourced.map((pkg) => `${pkg}: no source package found to offer`),
  ];
  const warnings = result.missingTexts.map((name) => `${name} is named by a bundled library's copyright file but is not on this system`);
  const text = nativeSection('Native libraries (bundled shared objects, from their Debian packages)', result.notices)
    + nativeSection('Licence texts the Debian copyright files refer to', result.licences)
    + sourceOffer(result.sources);
  return { text, errors, warnings };
}

const MODEL = `\n${RULE}\nOCR model\n${RULE}\n
eng.traineddata, from Tesseract's tessdata_fast 4.1.0 release
(https://github.com/tesseract-ocr/tessdata_fast/tree/4.1.0), is used under the
Apache License 2.0; its full text is in the Rust crates section above.
`;

function main(argv: string[]): number {
  const arg = (flag: string) => {
    const i = argv.indexOf(flag);
    return i >= 0 ? argv[i + 1] : undefined;
  };
  const out = arg('--out');
  if (!out) {
    console.error('Usage: bun scripts/third-party-notices.ts --out <file> [--vcpkg-share <dir>] [--debian-libs <dir>] [--appimage-runtime <file>]');
    return 2;
  }
  let native = '';
  let lgplAbove = false;
  const share = arg('--vcpkg-share');
  if (share) {
    const notices = vcpkgNotices(share);
    if (!notices.some((n) => n.name === 'tesseract') || !notices.some((n) => n.name === 'leptonica')) {
      console.error(`third-party-notices: no tesseract and leptonica copyright under ${share}`);
      return 1;
    }
    native += nativeSection('Native libraries (statically linked, from vcpkg)', notices);
  }
  const libs = arg('--debian-libs');
  if (libs) {
    const result = debianNotices(libs);
    const section = debianSection(result);
    for (const warning of section.warnings) console.log(`::warning title=Licence text not found::${warning}`);
    if (section.errors.length > 0) {
      for (const error of section.errors) console.log(`::error title=Bundled library without a notice::${error}`);
      return 1;
    }
    native += section.text;
    lgplAbove = result.licences.some((l) => /^LGPL-2(\.1)?$/.test(l.name) || /GNU LESSER GENERAL PUBLIC LICENSE\s+Version 2\.1/.test(l.text));
  }
  const runtime = arg('--appimage-runtime');
  if (runtime) {
    const notice = runtimeNotice(readFileSync(runtime), lgplAbove);
    if (!notice) {
      console.error(`third-party-notices: no licence statement found in ${runtime}`);
      return 1;
    }
    native += notice;
  }
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, crateNotices().trimEnd() + '\n' + STD + native + MODEL);
  console.log(`third-party-notices: wrote ${out}`);
  return 0;
}

if (import.meta.main) process.exit(main(process.argv.slice(2)));
