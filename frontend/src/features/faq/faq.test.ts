import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { EN } from '../../i18n/en';
import { TRANSLATED } from '../../i18n/languages';
import { parsePo } from '../../i18n/po';

it('gives the same answer beside the overlay setting', () => {
  expect(EN['settings.recognitionHelp'].text).toMatch(/never uploaded, and none are kept unless you turn on local diagnostics/);
});

// Players decide whether to turn the overlay on from this answer. It sends
// them to the setting that keeps captures, so it names that setting as
// Settings does, in every language.
it('says which setting keeps relic captures, by the name Settings gives it', () => {
  const setting = EN['settings.diagnostics'].text;
  const answer = EN['faq.reads.a3'].text;
  expect(answer).toContain(`unless you turn on <b>${setting}</b>`);
  expect(answer).toContain('Captures are never uploaded');
  expect(answer).not.toMatch(/English OCR|never saved/);
  for (const language of TRANSLATED) {
    const drafts = new Map(parsePo(readFileSync(`src/i18n/locales/${language}.po`, 'utf8')).entries.map((entry) => [entry.key, entry.translation]));
    expect(drafts.get('faq.reads.a3'), language).toContain(`<b>${drafts.get('settings.diagnostics')}</b>`);
  }
});
