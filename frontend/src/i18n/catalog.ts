// Keeps each language's catalog in step with the English source, and checks
// what a reviewer cannot see at a glance: arguments, plural syntax, tags and
// length. `bun scripts/i18n.ts` runs these over the files.
import { argumentNames, tagsIn, MessageError } from './message';
import { formatPo, parsePo, type PoEntry, type PoFile } from './po';
import type { Source } from './source';

type Sources = Record<string, Source>;

function notes(source: Source): string[] {
  return [source.note, ...(source.max ? [`Max ${source.max} characters.`] : [])];
}

/**
 * New keys arrive empty, removed keys go, and a changed English text turns
 * its translation back into a draft that remembers the English it came from.
 */
export function syncCatalog(sources: Sources, language: string, existing: PoFile | null): PoFile {
  const prior = new Map(existing?.entries.map(entry => [entry.key, entry]));
  const entries: PoEntry[] = Object.entries(sources).map(([key, source]) => {
    const old = prior.get(key);
    const entry: PoEntry = { key, english: source.text, translation: '', fuzzy: false, notes: notes(source) };
    if (!old) return entry;
    entry.translation = old.translation;
    entry.fuzzy = old.fuzzy;
    entry.previousEnglish = old.fuzzy ? old.previousEnglish : undefined;
    if (old.english !== source.text && old.translation) {
      entry.fuzzy = true;
      entry.previousEnglish = old.previousEnglish ?? old.english;
    }
    return entry;
  });
  return { language, entries };
}

export interface Coverage { total: number; translated: number; reviewed: number }

export interface CheckResult {
  errors: string[];
  warnings: string[];
  coverage: Record<string, Coverage>;
}

// Counted in graphemes: Thai vowel and tone marks stack on a letter and take no room.
const graphemes = new Intl.Segmenter('und', { granularity: 'grapheme' });
const visibleLength = (text: string) => [...graphemes.segment(text.replace(/\{[^{}]*\}/g, '').replace(/<\/?[a-z]+>/g, ''))].length;

// The same kinds of tags as the English, each closed. Not the same count: a
// plural can have more or fewer branches than English, each with its own tags.
function tagsMatch(translation: string, english: string): boolean {
  const RICH = new Set(['em', 'b', 'code', 'kbd', 'good', 'bad']);
  const name = (tag: string) => tag.replace(/[</>]/g, '');
  const split = (text: string) => {
    const tags = tagsIn(text);
    return { rich: tags.filter((tag) => RICH.has(name(tag))), literal: tags.filter((tag) => !RICH.has(name(tag))).join() };
  };
  const ours = split(translation);
  const theirs = split(english);
  const kinds = (tags: string[]) => [...new Set(tags.map(name))].sort().join();
  const balanced = [...new Set(ours.rich.map(name))]
    .every((tag) => ours.rich.filter((t) => t === `<${tag}>`).length === ours.rich.filter((t) => t === `</${tag}>`).length);
  // Text such as /proc/<pid>/mem is not a tag: it stays exactly as in English.
  return balanced && kinds(ours.rich) === kinds(theirs.rich) && ours.literal === theirs.literal;
}

/**
 * The keys still waiting for a draft in some catalog. Only this backlog may
 * stay empty: a message added after it needs a draft, fuzzy is enough, in
 * every catalog. The backlog only shrinks.
 */
export function untranslatedKeys(sources: Sources, files: Record<string, string>, backlog: readonly string[]): string[] {
  const empty = new Set<string>();
  for (const raw of Object.values(files)) {
    let file: PoFile;
    try { file = parsePo(raw); } catch { continue; }
    for (const entry of file.entries) if (!entry.translation) empty.add(entry.key);
  }
  return backlog.filter(key => key in sources && empty.has(key));
}

export function checkCatalogs(sources: Sources, files: Record<string, string>, languages: readonly string[], backlog?: readonly string[]): CheckResult {
  const result: CheckResult = { errors: [], warnings: [], coverage: {} };
  const waiting = new Set(backlog);
  const sourceArgs = new Map<string, string[]>();
  for (const [key, source] of Object.entries(sources)) {
    try { sourceArgs.set(key, argumentNames(source.text)); }
    catch (error) { result.errors.push(`en ${key}: ${(error as Error).message}`); }
  }
  for (const language of languages) {
    const raw = files[language];
    if (raw === undefined) { result.errors.push(`${language}: catalog missing; run bun scripts/i18n.ts --write`); continue; }
    let file: PoFile;
    try { file = parsePo(raw); }
    catch (error) { result.errors.push(`${language}: ${(error as Error).message}`); continue; }
    if (file.language !== language) result.errors.push(`${language}: header says Language: ${file.language}`);
    if (formatPo(syncCatalog(sources, language, file)) !== raw) {
      result.errors.push(`${language}: out of step with en.ts; run bun scripts/i18n.ts --write`);
    }
    const coverage: Coverage = { total: Object.keys(sources).length, translated: 0, reviewed: 0 };
    for (const entry of file.entries) {
      const source = sources[entry.key];
      if (source && !entry.translation && backlog && !waiting.has(entry.key)) {
        result.errors.push(`${language} ${entry.key}: no translation; a new message needs a draft (fuzzy is enough) in every catalog`);
      }
      if (!source || !entry.translation) continue;
      coverage.translated++;
      if (!entry.fuzzy) coverage.reviewed++;
      const where = `${language} ${entry.key}`;
      try {
        const args = argumentNames(entry.translation);
        const expected = sourceArgs.get(entry.key) ?? [];
        if (args.join() !== expected.join()) result.errors.push(`${where}: uses {${args.join(', ')}} but English uses {${expected.join(', ')}}`);
      } catch (error) {
        result.errors.push(`${where}: ${error instanceof MessageError ? error.message : String(error)}`);
      }
      if (!tagsMatch(entry.translation, source.text)) result.errors.push(`${where}: tags differ from English (${tagsIn(source.text).join(' ') || 'none'})`);
      if (source.max && visibleLength(entry.translation) > source.max) {
        result.warnings.push(`${where}: ${visibleLength(entry.translation)} characters, the space holds about ${source.max}`);
      }
    }
    result.coverage[language] = coverage;
  }
  if (backlog) {
    const current = new Set(untranslatedKeys(sources, files, backlog));
    const done = backlog.filter(key => !current.has(key));
    if (done.length) result.errors.push(`backlog lists ${done.join(', ')}, translated or removed since; run bun scripts/i18n.ts --write`);
  }
  return result;
}
