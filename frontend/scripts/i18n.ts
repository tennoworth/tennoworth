// Translation catalogs: `--write` brings every locales/*.po in step with
// src/i18n/en.ts and drops finished keys from the backlog. Without --write it
// only checks: it fails on a catalog that is out of step, has a broken
// translation, or leaves a message outside the backlog without a draft, and
// prints each language's progress.

import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { EN } from '../src/i18n/en';
import { TRANSLATED } from '../src/i18n/languages';
import { checkCatalogs, syncCatalog, untranslatedKeys } from '../src/i18n/catalog';
import { formatPo, parsePo } from '../src/i18n/po';

const path = (language: string) => new URL(`../src/i18n/locales/${language}.po`, import.meta.url);
const read = (language: string) => (existsSync(path(language)) ? readFileSync(path(language), 'utf8') : undefined);
const backlogPath = new URL('../src/i18n/backlog.json', import.meta.url);

if (process.argv.includes('--write')) {
  for (const language of TRANSLATED) {
    const raw = read(language);
    writeFileSync(path(language), formatPo(syncCatalog(EN, language, raw === undefined ? null : parsePo(raw))));
  }
}

const files = Object.fromEntries(TRANSLATED.flatMap(language => {
  const raw = read(language);
  return raw === undefined ? [] : [[language, raw]];
}));
let backlog: string[] = JSON.parse(readFileSync(backlogPath, 'utf8'));
if (process.argv.includes('--write')) {
  backlog = untranslatedKeys(EN, files, backlog);
  writeFileSync(backlogPath, `${JSON.stringify(backlog, null, 2)}\n`);
}
const { errors, warnings, coverage } = checkCatalogs(EN, files, TRANSLATED, backlog);
for (const [language, { total, translated, reviewed }] of Object.entries(coverage)) {
  console.log(`${language.padEnd(8)} ${translated}/${total} translated, ${reviewed} reviewed`);
}
for (const warning of warnings) console.warn(`warning: ${warning}`);
console.log(`${backlog.length} messages in the backlog still lack a draft somewhere`);
for (const error of errors) console.error(`error: ${error}`);
if (errors.length) process.exit(1);
