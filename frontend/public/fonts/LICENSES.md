# Self-hosted fonts

Every face here is licensed under the SIL Open Font License 1.1 and is served
from this origin only - the app makes no third-party requests, and the CSP's
`font-src 'self'` would block them anyway. The font files live in
[`frontend/src/fonts`](../../src/fonts), so each build gives them a name made
from their content under `/assets/`, which browsers keep for good. This notice
and `IBM-Plex-OFL.txt`, IBM's copyright and license text, ship beside them at
`/fonts/`.

`scripts/build-fonts.py` builds all of them from IBM's npm packages, whose
SHA-256 it pins and checks:

| Package | Version | File inside it |
|---|---|---|
| `@ibm/plex-sans-variable` | 1.0.0 | `fonts/complete/ttf/IBM Plex Sans Var-Roman.ttf` |
| `@ibm/plex-mono-variable` | 1.0.0 | `fonts/complete/ttf/IBM Plex Mono Var-Roman.ttf` |
| `@ibm/plex-math` | 1.1.0 | `fonts/complete/woff2/IBMPlexMath-Regular.woff2` |

    python3 -I scripts/build-fonts.py <empty directory>          # rebuild
    python3 -I scripts/build-fonts.py <empty directory> --check  # compare only

The files are subsets, with the weight range cut to what the app uses; outlines
and hinting are unchanged.

| File | Family · weights | Used for | Copyright |
|---|---|---|---|
| `ibm-plex-sans-{latin,latin-ext,cyrillic}.woff2` | IBM Plex Sans, variable 400-700, width 85-100 | body copy (`--font-body`) at width 100; labels and headings (`--font-ui`) at width 85, declared as IBM Plex Sans Condensed | © IBM Corp. |
| `ibm-plex-mono-{latin,latin-ext,cyrillic}.woff2` | IBM Plex Mono, variable 400-600 | numerals / code (`--font-mono`) | © IBM Corp. |
| `ibm-plex-math-shapes.woff2` | IBM Plex Math Regular, shapes only | carets, markers and ⚠, first in every stack | © IBM Corp. |

A browser downloads a script's file only when a page shows a character from it.
To add a character, add it to the script's list and to the matching
`unicode-range` in `src/app.css`. Japanese, Korean, Chinese and Thai use the
reader's system fonts, named per language in `src/app.css`; so do ✎ ✗ and ⠿,
which Plex does not draw.

Full OFL text: https://openfontlicense.org/open-font-license-official-text/

The OFL permits bundling and redistribution with software; it forbids selling
the font files on their own and using the Reserved Font Names for modified
versions.
