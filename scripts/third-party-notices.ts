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

/** One notice per Debian package that supplied a bundled library, from the
 *  package's own copyright file, then once each the full licence texts those
 *  files point at in common-licenses: Debian keeps the GPL and LGPL texts
 *  there instead of in each copyright file, and other distributions have no
 *  such directory. `owner` and the directories are injectable for tests. */
export function debianNotices(
  libs: string, owner = debianOwner, docs = '/usr/share/doc', common = '/usr/share/common-licenses',
): { notices: NativeNotice[]; licences: NativeNotice[]; unowned: string[] } {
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
  for (const name of [...named].sort()) {
    const path = join(common, name);
    if (!existsSync(path) || !statSync(path).isFile()) {
      unowned.push(`common-licenses/${name} (named by a copyright file, not found)`);
      continue;
    }
    const real = realpathSync(path);
    if (seen.has(real)) continue;
    seen.add(real);
    licences.push({ name, text: readFileSync(path, 'utf8') });
  }
  return { notices, licences, unowned };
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
    console.error('Usage: bun scripts/third-party-notices.ts --out <file> [--vcpkg-share <dir>] [--debian-libs <dir>]');
    return 2;
  }
  let native = '';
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
    const { notices, licences, unowned } = debianNotices(libs);
    for (const path of unowned) console.log(`::warning title=Bundled library without a notice::${path}: no Debian copyright file found, so its notice is missing`);
    native += nativeSection('Native libraries (bundled shared objects, from their Debian packages)', notices);
    native += nativeSection('Licence texts the Debian copyright files refer to', licences);
  }
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, crateNotices().trimEnd() + '\n' + STD + native + MODEL);
  console.log(`third-party-notices: wrote ${out}`);
  return 0;
}

if (import.meta.main) process.exit(main(process.argv.slice(2)));
