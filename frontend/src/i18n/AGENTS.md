# i18n/ - translated text

Parent rules: [`../../AGENTS.md`](../../AGENTS.md). Message syntax, rich tags and
the catalog workflow are in
[`../../../docs/translating.md`](../../../docs/translating.md).

- Call `t()` at render time (markup, `$derived`, a function), never in a
  module-level constant, which freezes the English. Do not shadow `t`.
- Dates and numbers use `toLocale*(formatLocale())`. A plain `{x}` given a number
  is grouped for the locale, so pass years and ids as strings.
- Tagged messages render through `ui/Rich.svelte`, never `{@html}`; style its
  elements from the parent with `:global(...)`.
- `domain/` does not import `i18n`: return codes and word them in the view. Never
  branch on displayed text.
- After changing English, run `bun scripts/i18n.ts --write`. A new message ships
  with a fuzzy draft in every catalog; `backlog.json` only shrinks.
- The overlay window reads its language from local storage, because it has no
  settings permission. The hosted site stays English.
- Check layouts with the preview's `&lang=pseudo`.
