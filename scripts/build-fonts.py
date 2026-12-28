"""Rebuild frontend/src/fonts from IBM's official Plex packages.

    python3 -I scripts/build-fonts.py <empty working directory> [--check]

Needs fonttools and brotli (built with 4.69.1 and 1.2.0). Downloads the pinned packages,
refuses one whose checksum differs, and writes the subsets that
frontend/src/app.css declares. --check writes nothing and fails when a
committed file differs from what the sources give.
"""
import hashlib
import io
import sys
import tarfile
import urllib.request
from pathlib import Path

from fontTools.subset import Options, Subsetter, parse_unicodes
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

OUT = Path(__file__).resolve().parent.parent / 'frontend/src/fonts'

# package: version, sha256 of the npm tarball, font inside it
SOURCES = {
    'plex-sans-variable': ('1.0.0', '915523d6911c30751457257d0b410e6352491c89518a9354f453c4d7b493529d',
                           'package/fonts/complete/ttf/IBM Plex Sans Var-Roman.ttf'),
    'plex-mono-variable': ('1.0.0', 'b16f494bb0ca5cdc687a0a950021f4e2c1d9233ade05baf971522677e5ee6be8',
                           'package/fonts/complete/ttf/IBM Plex Mono Var-Roman.ttf'),
    'plex-math': ('1.1.0', '44bfdc9911bc6edb3963775c68c3fcaf921de2eda1898a9d1611d1d93ecf2b42',
                  'package/fonts/complete/woff2/IBMPlexMath-Regular.woff2'),
}

# The same ranges as the unicode-range of each @font-face in app.css.
LATIN = ('U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+0394,'
         'U+2000-206F,U+20AC,U+2122,U+2190-2193,U+2197,U+2212,U+2215,U+2248,U+2264-2265,U+2713,U+FEFF,U+FFFD')
LATIN_EXT = 'U+0100-0130,U+0132-0151,U+0154-024F,U+0259,U+1E9E,U+20A0-20AB,U+20AD-20C0'
CYRILLIC = 'U+0400-045F,U+0490-0491,U+04B0-04B1,U+2116'
SHAPES = ('U+232C,U+25B2-25B4,U+25B6,U+25B8,U+25BA,U+25BC,U+25BE,U+25C0,U+25C2,U+25C8,'
          'U+2610-2611,U+2699,U+26A0')

SANS_AXES = {'wght': (400, 700)}
MONO_AXES = {'wght': (400, 600)}
TEXT_FEATURES = ['ccmp', 'kern', 'liga', 'locl', 'mark', 'mkmk', 'rvrn']

# IBM's copyright, trademark and license entries stay as they are.
LEGAL_NAMES = {0, 7, 13, 14}

FILES = [
    ('tennoworth-sans-latin', 'plex-sans-variable', SANS_AXES, LATIN),
    ('tennoworth-sans-latin-ext', 'plex-sans-variable', SANS_AXES, LATIN_EXT),
    ('tennoworth-sans-cyrillic', 'plex-sans-variable', SANS_AXES, CYRILLIC),
    ('tennoworth-mono-latin', 'plex-mono-variable', MONO_AXES, LATIN),
    ('tennoworth-mono-latin-ext', 'plex-mono-variable', MONO_AXES, LATIN_EXT),
    ('tennoworth-mono-cyrillic', 'plex-mono-variable', MONO_AXES, CYRILLIC),
    ('tennoworth-math-shapes', 'plex-math', None, SHAPES),
]


def source(package: str, work: Path) -> bytes:
    version, digest, member = SOURCES[package]
    archive = work / f'{package}-{version}.tgz'
    if not archive.exists():
        url = f'https://registry.npmjs.org/@ibm/{package}/-/{archive.name}'
        with urllib.request.urlopen(url, timeout=60) as response:
            archive.write_bytes(response.read())
    data = archive.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        sys.exit(f'{archive}: checksum differs from the pinned {package} {version}')
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        return tar.extractfile(member).read()


def saved(font: TTFont) -> bytes:
    out = io.BytesIO()
    font.save(out)
    return out.getvalue()


def opened(data: bytes) -> TTFont:
    return TTFont(io.BytesIO(data), recalcTimestamp=False)


def subset(data: bytes, axes: dict | None, unicodes: str) -> bytes:
    font = opened(data)
    if axes:
        font = opened(saved(instantiateVariableFont(font, axes)))
    options = Options()
    options.layout_features = TEXT_FEATURES if axes else []
    options.hinting = axes is not None
    subsetter = Subsetter(options)
    subsetter.populate(unicodes=parse_unicodes(unicodes))
    subsetter.subset(font)
    # The font licence reserves the name "Plex" for unmodified files.
    for record in font['name'].names:
        if record.nameID not in LEGAL_NAMES:
            record.string = record.toUnicode().replace('IBM Plex', 'TennoWorth').replace('IBMPlex', 'TennoWorth')
    font.flavor = 'woff2'
    return saved(font)


def main() -> None:
    arguments = [a for a in sys.argv[1:] if a != '--check']
    check = '--check' in sys.argv
    if len(arguments) != 1:
        sys.exit(__doc__)
    work = Path(arguments[0])
    work.mkdir(parents=True, exist_ok=True)
    sources = {package: source(package, work) for package in SOURCES}
    stale = []
    for name, package, axes, unicodes in FILES:
        built, target = subset(sources[package], axes, unicodes), OUT / f'{name}.woff2'
        if check:
            if not target.exists() or target.read_bytes() != built:
                stale.append(target.name)
        else:
            target.write_bytes(built)
        print(f'{target.name}: {len(built)} bytes, sha256 {hashlib.sha256(built).hexdigest()}')
    if stale:
        sys.exit(f'Differs from its source: {", ".join(stale)}')


if __name__ == '__main__':
    main()
