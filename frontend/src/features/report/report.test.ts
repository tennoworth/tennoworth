/// <reference types="node" />
import { afterEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import inbox from '../../../../tests/fixtures/feedback.json';
import {
  alreadyReported, boxMark, newReportRef, privateReport, REPORT_TYPES, sendOutcome, collectRegions, commentText, cropRect, factsMarkdown, fileDate, issueLink, MAX_LINK, pointableRoot, privateRects,
  regionsAt, reportText, rowFacts, type IssueFields,
} from './report';

const VIEWPORT = { x: 0, y: 0, w: 1360, h: 820 };

// jsdom has no layout: each element gets the rectangle the test gives it.
function place(el: Element, x: number, y: number, w: number, h: number) {
  el.getBoundingClientRect = () => ({ x, y, width: w, height: h, left: x, top: y, right: x + w, bottom: y + h, toJSON: () => ({}) }) as DOMRect;
}

function sellTable() {
  document.body.innerHTML = `
    <section class="ui-panel"><h2>Sell</h2>
      <div class="scroll"><table>
        <thead><tr><th>Item</th><th data-report-private>Own</th><th><button>Low ask<svg><text>↓</text></svg></button></th><th>Advice</th><th><span class="sr-only">Actions</span></th></tr></thead>
        <tbody>
          <tr data-report-item="arcane_energize" data-report-name="Arcane Energize">
            <td>Arcane Energize · rank 0</td><td data-report-private>12 / sell 12</td><td>5p<span class="sr-only"> per unit</span></td><td>Wait | dip<span data-report-private> · 3 trades</span></td><td><button>List</button></td>
          </tr>
        </tbody>
      </table></div>
    </section>`;
  const panel = document.querySelector('section')!;
  const row = document.querySelector('tbody tr')!;
  const cells = Array.from(row.querySelectorAll('td'));
  place(panel, 240, 60, 1080, 400);
  place(document.querySelector('.scroll')!, 241, 100, 1079, 300);
  place(document.querySelector('table')!, 241, 100, 1079, 300);
  place(row, 241, 140, 1079, 37);
  cells.forEach((c, i) => place(c, 241 + i * 200, 140, 200, 37));
  document.querySelectorAll('th').forEach((th, i) => place(th, 241 + i * 200, 100, 200, 30));
  place(document.querySelector('h2')!, 250, 64, 80, 20);
  return { panel, row, cells };
}

afterEach(() => { document.body.innerHTML = ''; });

describe('what the app knew about a row', () => {
  it('pairs each column header with the row value, skipping buttons and never reading private cells', () => {
    const { row } = sellTable();
    expect(rowFacts(row as HTMLTableRowElement)).toEqual([
      { key: 'Item', value: 'Arcane Energize · rank 0' },
      { key: 'Own', value: '', private: true },
      { key: 'Low ask', value: '5p per unit' },
      { key: 'Advice', value: 'Wait | dip' },
    ]);
  });

  it('offers the row, its cells, the table and the panel, smallest first under the pointer', () => {
    sellTable();
    const regions = collectRegions(document.body, VIEWPORT);
    const under = regionsAt(regions, 650, 150);
    expect(under.map((r) => r.kind)).toEqual(['cell', 'row', 'table', 'panel']);
    expect(under[0].name).toBe('Low ask · Arcane Energize');
    expect(under[1].item).toEqual({ slug: 'arcane_energize', name: 'Arcane Energize' });
    expect(under[3].name).toBe('Sell');
  });

  it('leaves out the report surface itself and anything off screen', () => {
    const { panel } = sellTable();
    expect(collectRegions(document.body, VIEWPORT, panel)).toEqual([]);
    place(panel, 2000, 60, 500, 400);
    expect(collectRegions(document.body, VIEWPORT).some((r) => r.kind === 'panel')).toBe(false);
  });

  it('offers only the open modal dialog while one covers the page', () => {
    sellTable();
    const dialog = document.createElement('dialog');
    dialog.setAttribute('open', '');
    dialog.innerHTML = '<h3>Language</h3>';
    document.body.append(dialog);
    expect(pointableRoot(document)).toBe(document.body);
    dialog.matches = ((selector: string): boolean => selector === ':modal') as unknown as typeof dialog.matches;
    expect(pointableRoot(document)).toBe(dialog);
    expect(pointableRoot(document, dialog)).toBe(document.body);
  });

  it('names a row without reading private text into the issue title', () => {
    document.body.innerHTML = `<table><thead><tr><th>Item</th><th>Ask</th></tr></thead><tbody><tr><td>Ash Prime Systems<small data-report-private>5 owned</small></td><td>9p</td></tr><tr><td data-report-private>SomePlayer123</td><td>8p</td></tr></tbody></table>`;
    const rows = Array.from(document.querySelectorAll('tbody tr'));
    rows.forEach((r, i) => { place(r, 0, 20 + i * 20, 300, 20); Array.from(r.children).forEach((c, j) => place(c, j * 150, 20 + i * 20, 150, 20)); });
    document.querySelectorAll('th').forEach((th, j) => place(th, j * 150, 0, 150, 20));
    const names = collectRegions(document.body, VIEWPORT).map((r) => `${r.name} ${r.facts.map((f) => f.value).join(' ')}`).join('|');
    expect(names).toContain('Ash Prime Systems');
    expect(names).not.toMatch(/owned|SomePlayer123/);
  });

  it('blacks out a whole column when only its header is marked', () => {
    document.body.innerHTML = `<table><thead><tr><th>Item</th><th data-report-private>Qty</th></tr></thead><tbody><tr><td>A</td><td>7</td></tr></tbody></table>`;
    const [, qtyHead] = Array.from(document.querySelectorAll('th'));
    const [, qty] = Array.from(document.querySelectorAll('td'));
    place(qtyHead, 100, 0, 50, 20);
    place(qty, 100, 20, 50, 20);
    place(document.querySelectorAll('td')[0], 0, 20, 100, 20);
    expect(privateRects(document.body, VIEWPORT)).toContainEqual({ x: 100, y: 20, w: 50, h: 20 });
    expect(rowFacts(document.querySelector('tbody tr') as HTMLTableRowElement)).toEqual([{ key: 'Item', value: 'A' }, { key: 'Qty', value: '', private: true }]);
  });

  it('measures from the window, not from the transparent margin around it', () => {
    sellTable();
    expect(privateRects(document.body, { x: 14, y: 10, w: 600, h: 150 })).toEqual([
      { x: 427, y: 90, w: 173, h: 30 },
      { x: 427, y: 130, w: 173, h: 20 },
    ]);
  });

  it('finds the private rectangles to black out', () => {
    sellTable();
    expect(privateRects(document.body, VIEWPORT)).toEqual([
      { x: 441, y: 100, w: 200, h: 30 },
      { x: 441, y: 140, w: 200, h: 37 },
    ]);
  });

  it('gives a dragged box the facts of the row it covers', () => {
    sellTable();
    const mark = boxMark({ x: 230, y: 130, w: 1100, h: 60 }, collectRegions(document.body, VIEWPORT));
    expect(mark.kind).toBe('box');
    expect(mark.item?.slug).toBe('arcane_energize');
    expect(mark.facts.map((f) => f.key)).toContain('Low ask');
  });
});

describe('the picture', () => {
  it('crops to the marks with a margin, widened so a single row stays readable', () => {
    const crop = cropRect([{ x: 241, y: 679, w: 1079, h: 37 }], VIEWPORT);
    expect(crop.x).toBe(217);
    expect(crop.w).toBe(1127);
    expect(crop.h).toBeCloseTo(1127 / 2.4, 5);
    expect(crop.y + crop.h).toBeLessThanOrEqual(VIEWPORT.h);
  });

  it('takes in the row around a lone cell', () => {
    const crop = cropRect([{ x: 600, y: 300, w: 85, h: 37 }], VIEWPORT);
    expect(crop.w).toBe(560);
    expect(crop.x).toBeCloseTo(600 + 85 / 2 - 280, 5);
  });

  it('is the whole window without marks', () => {
    expect(cropRect([], VIEWPORT)).toEqual(VIEWPORT);
  });
});

const forms = Object.fromEntries(['wrong-number', 'bug-report', 'improvement'].map((name) => [name, readFileSync(`../.github/ISSUE_TEMPLATE/${name}.yml`, 'utf8')]));
const fieldIds = (form: string) => new Set(Array.from(form.matchAll(/^\s+id:\s*([\w-]+)/gm), (m) => m[1]));
const inputIds = (form: string) => new Set(Array.from(form.matchAll(/type:\s*(input|textarea)\s*\n\s+id:\s*([\w-]+)/g), (m) => m[2]));

function fields(over: Partial<IssueFields> = {}): IssueFields {
  return {
    type: 'wrong',
    item: { slug: 'arcane_energize', name: 'Arcane Energize' },
    subject: 'Row · Arcane Energize',
    note: 'it sells for 7p in chat',
    groups: [
      { title: 'Mark 1 · Arcane Energize', facts: [{ key: 'Low ask', value: '5p' }, { key: 'Own', value: '', private: true }] },
      { title: 'App', facts: [{ key: 'View', value: 'Sell' }] },
    ],
    surface: 'Desktop app',
    version: '0.10.116 (build abc1234)',
    os: 'Linux',
    ...over,
  };
}

describe('the GitHub issue', () => {
  it('opens the Price looks wrong form with the item, the figures and the note', () => {
    const url = new URL(issueLink(fields()).url);
    expect(url.searchParams.get('template')).toBe('wrong-number.yml');
    expect(url.searchParams.get('title')).toBe('Price looks wrong: Arcane Energize');
    expect(url.searchParams.get('item')).toBe('Arcane Energize (arcane_energize)');
    expect(url.searchParams.get('expected')).toBe('it sells for 7p in chat');
    expect(url.searchParams.get('shown')).toContain('| Low ask | 5p |');
    expect(url.searchParams.get('shown')).not.toContain('Own');
  });

  it('fills only fields each form has, and only text fields, which are all GitHub prefills', () => {
    const forms_: Record<string, string> = { wrong: 'wrong-number', broke: 'bug-report', confusing: 'improvement', idea: 'improvement' };
    for (const type of ['wrong', 'broke', 'confusing', 'idea'] as const) {
      const url = new URL(issueLink(fields({ type })).url);
      const form = forms[forms_[type]];
      expect(url.searchParams.get('template')).toBe(`${forms_[type]}.yml`);
      for (const key of url.searchParams.keys()) {
        if (key === 'template' || key === 'title') continue;
        expect(fieldIds(form), `${type}: ${key}`).toContain(key);
        expect(inputIds(form), `${type}: ${key} must be a text field`).toContain(key);
      }
    }
  });

  it('fills every required field, so GitHub never refuses Create for a note left empty', () => {
    const requiredIds = (form: string) => Array.from(form.matchAll(/\n    id:\s*([\w-]+)\n(?:(?:      |    (?!id:)).*\n)*?    validations:\n      required: true/g), (m) => m[1]);
    const forms_: Record<string, string> = { wrong: 'wrong-number', broke: 'bug-report', confusing: 'improvement', idea: 'improvement' };
    for (const type of ['wrong', 'broke', 'confusing', 'idea'] as const) {
      const url = new URL(issueLink(fields({ type, note: '', item: undefined, subject: '' })).url);
      for (const id of requiredIds(forms[forms_[type]])) expect(url.searchParams.get(id), `${type}: ${id}`).toBeTruthy();
    }
    expect(requiredIds(forms['wrong-number'])).toEqual(['item']);
  });

  it('labels a Price looks wrong issue so the site can list it as already reported', () => {
    expect(forms['wrong-number']).toMatch(/labels:\s*\[[^\]]*wrong-number/);
  });

  it('drops the shared context before the marks when the link would be too long', () => {
    const many = Array.from({ length: 200 }, (_, i) => ({ key: `Fact ${i}`, value: 'x'.repeat(30) }));
    const big = fields({ groups: [{ title: 'Mark 1', facts: [{ key: 'Low ask', value: '5p' }] }, { title: 'App', facts: many }] });
    const { url, trimmed } = issueLink(big);
    expect(trimmed).toBe(true);
    expect(url.length).toBeLessThanOrEqual(MAX_LINK);
    expect(new URL(url).searchParams.get('shown')).toContain('| Low ask | 5p |');
  });

  it('names a mark that has no figures, so the issue says what was marked', () => {
    expect(factsMarkdown([{ title: 'Mark 1 · Türkçe', facts: [] }, { title: 'App', facts: [{ key: 'View', value: 'landing' }] }]))
      .toBe('**Mark 1 · Türkçe**\n\n**App**\n\n| | |\n|---|---|\n| View | landing |');
  });

  it('carries the app state with Something broke, and keeps its codes, the marks and the note when it does not fit', () => {
    const signatures = ['scan.endpoint_rejected.403', 'market.http_error.503'];
    const small = issueLink(fields({ type: 'broke', diagnostics: { text: 'Problem signatures: all\n{"screen":"sell"}', signatures } }));
    expect(small).toMatchObject({ trimmed: false, stateLeftOut: false });
    expect(new URL(small.url).searchParams.get('attachments')).toContain('{"screen":"sell"}');

    const big = issueLink(fields({ type: 'broke', diagnostics: { text: `STATE ${'x'.repeat(MAX_LINK)}`, signatures } }));
    expect(big).toMatchObject({ trimmed: false, stateLeftOut: true });
    expect(big.url.length).toBeLessThanOrEqual(MAX_LINK);
    const sent = new URL(big.url).searchParams;
    expect(sent.get('happened')).toBe('it sells for 7p in chat');
    expect(sent.get('attachments')).toContain('| Low ask | 5p |');
    expect(sent.get('attachments')).toContain('- scan.endpoint_rejected.403\n- market.http_error.503');
    expect(sent.get('attachments')).not.toContain('STATE');
  });

  it('stays under the cap with more codes than fit, keeping the most serious', () => {
    const signatures = Array.from({ length: 400 }, (_, i) => `scan.code_number_${i}`);
    const { url, stateLeftOut } = issueLink(fields({ type: 'broke', note: 'é'.repeat(4000), diagnostics: { text: 'x'.repeat(MAX_LINK), signatures } }));
    expect(stateLeftOut).toBe(true);
    expect(url.length).toBeLessThanOrEqual(MAX_LINK);
    expect(new URL(url).searchParams.get('attachments')).toContain('- scan.code_number_0\n');
    expect(new URL(url).searchParams.get('happened')).toMatch(/^é{100}/);
  });

  it('gives an open report the whole note and figures to paste, never a private value', () => {
    const text = commentText(fields({ note: 'n'.repeat(MAX_LINK) }));
    expect(text).toContain('n'.repeat(MAX_LINK));
    expect(text).toContain('| Low ask | 5p |');
    expect(text).toContain('Desktop app 0.10.116 (build abc1234) · Linux');
    expect(text).not.toContain('Own');
  });

  it('keeps the app state in the saved file', () => {
    expect(reportText(fields({ type: 'broke', diagnostics: { text: 'STATE', signatures: [] } }), 'link')).toContain('STATE');
  });

  it('stays under the link cap even when the note alone is too long', () => {
    const { url, trimmed } = issueLink(fields({ note: '価格がおかしい'.repeat(120) }));
    expect(trimmed).toBe(true);
    expect(url.length).toBeLessThanOrEqual(MAX_LINK);
    expect(new URL(url).searchParams.get('expected')?.startsWith('価格がおかしい')).toBe(true);
    expect(new URL(url).searchParams.get('shown'), 'the figures outlast the note').toContain('| Low ask | 5p |');
  });

  it('leaves out what is scrolled out of its pane', () => {
    document.body.innerHTML = `<div id="pane" style="overflow:auto"><table><thead><tr><th>Item</th></tr></thead><tbody><tr data-report-item="a" data-report-name="A"><td>A</td></tr></tbody></table></div>`;
    place(document.getElementById('pane')!, 0, 0, 500, 100);
    place(document.querySelector('table')!, 0, 0, 500, 400);
    place(document.querySelector('th')!, 0, 0, 500, 30);
    place(document.querySelector('tr[data-report-item]')!, 0, 300, 500, 30);
    place(document.querySelector('td')!, 0, 300, 500, 30);
    expect(collectRegions(document.body, VIEWPORT).filter((r) => r.kind === 'row')).toEqual([]);
  });

  it('keeps a table cell from breaking the markdown table', () => {
    expect(factsMarkdown([{ title: 'Row', facts: [{ key: 'Advice', value: 'Wait | dip\nnear low' }] }])).toContain('| Advice | Wait \\| dip near low |');
    expect(factsMarkdown([{ title: 'Row', facts: [{ key: 'Note', value: 'a\\|b' }] }]), 'a backslash survives beside a pipe').toContain('| Note | a\\\\\\|b |');
  });

  it('writes the saved file without private facts, with the link to post it', () => {
    const text = reportText(fields(), 'https://example.test/issue');
    expect(text).toContain('Price looks wrong: Arcane Energize (arcane_energize)');
    expect(text).toContain('Low ask: 5p');
    expect(text).not.toContain('Own');
    expect(text).toContain('https://example.test/issue');
  });
});

describe('already reported', () => {
  it('lists each open issue about the marked items once', () => {
    const open = { generated: '', items: { caustic_scope: [{ number: 812, opened: '2026-12-19' }] } };
    const caustic = { slug: 'caustic_scope', name: 'Caustic Scope' };
    expect(alreadyReported(open, [caustic, undefined, caustic])).toEqual([{ number: 812, opened: '2026-12-19', item: caustic }]);
    expect(alreadyReported(null, [caustic])).toEqual([]);
  });
});

it('names the saved file by the local date', () => {
  expect(fileDate(new Date(2026, 11, 5, 23, 59))).toBe('2026-12-05');
});

describe('a report sent to the private inbox', () => {
  const fields: IssueFields = {
    type: 'wrong', item: { slug: 'arcane_energize', name: 'Arcane Energize' }, subject: 'Row', note: 'sells for 7p',
    groups: [{ title: 'Mark 1', facts: [{ key: 'Low ask', value: '62p' }, { key: 'Seller', value: 'SomePlayer123', private: true }] }],
    surface: 'Desktop app', version: '0.10.118 (build 1a2b3c4)', os: 'Linux',
  };

  it('carries the note and the facts, never a private value or a GitHub link', () => {
    const ref = newReportRef();
    expect(ref).toMatch(/^[0-9a-f]{64}$/);
    expect(newReportRef()).not.toBe(ref);
    const sent = privateReport(fields, { ref, surface: 'desktop', contact: '  tenno ', picture: 'cGljdHVyZQ==' });
    expect(sent).toEqual({ v: 1, ref, kind: 'wrong', surface: 'desktop', version: '0.10.118 (build 1a2b3c4)', os: 'Linux', item: 'arcane_energize', text: reportText(fields), contact: 'tenno', picture: 'cGljdHVyZQ==' });
    expect(sent.text).toContain('sells for 7p');
    expect(sent.text).toContain('Low ask: 62p');
    expect(sent.text).not.toMatch(/SomePlayer123|github/i);
  });

  it('leaves out what the player did not give', () => {
    expect(privateReport({ ...fields, item: undefined, os: null }, { ref: 'a', surface: 'website', contact: ' ', picture: null })).toMatchObject({ os: null, item: null, contact: null, picture: null });
  });

  it('counts a report kept by an earlier press as sent, and never an unclear answer', () => {
    expect([204, 409].map((status) => sendOutcome(status, false))).toEqual(['sent', 'sent']);
    expect([400, 413, 422].map((status) => sendOutcome(status, false))).toEqual(['refused', 'refused', 'refused']);
    expect(sendOutcome(429, false)).toBe('busy');
    expect([null, 200, 302, 404, 408, 500, 503].map((status) => sendOutcome(status, false))).toEqual(Array(7).fill('unconfirmed'));
  });

  // The contract the inbox's own tests read too.
  it('sends what the inbox takes, within its limits', () => {
    const long = privateReport({ ...fields, version: 'v'.repeat(200), os: 'o'.repeat(200) }, { ref: newReportRef(), surface: 'desktop', contact: 'c'.repeat(200), picture: null });
    expect(Object.keys(long).sort()).toEqual(Object.keys(inbox.accepted[0]).sort());
    expect({ contact: long.contact?.length, version: long.version.length, os: long.os?.length })
      .toEqual({ contact: inbox.limits.contact_chars, version: inbox.limits.version_chars, os: inbox.limits.os_chars });
    expect(REPORT_TYPES).toEqual(inbox.kinds);
    expect(inbox.accepted.map((report) => report.surface)).toEqual(['desktop', 'website']);
    expect(inbox.accepted.map((report) => report.v)).toEqual([long.v, long.v]);
  });

  it('gives every answer of the inbox its meaning', () => {
    const meaning = Object.fromEntries(Object.entries(inbox.answers).map(([name, status]) => [name, sendOutcome(status, false)]));
    expect(meaning).toEqual({
      kept: 'sent', already_kept: 'sent', invalid: 'refused', too_large: 'refused', send_without_picture: 'refused', too_many: 'busy', unavailable: 'unconfirmed',
    });
  });

  it('never calls an edited resend sent when an earlier version is what was kept', () => {
    expect(sendOutcome(409, true)).toBe('earlier');
    expect(sendOutcome(204, true)).toBe('sent');
  });

  it('shortens a note of any length without splitting an emoji', () => {
    for (const type of ['wrong', 'broke', 'idea'] as const) {
      for (let length = 0; length < 60; length += 1) {
        const note = `${'я'.repeat(length)}${'Цена 🙂 не та 🎉. '.repeat(120)}`;
        const { url } = issueLink({ ...fields, type, item: undefined, subject: '', note });
        expect(url.length).toBeLessThanOrEqual(MAX_LINK);
        expect(url).toContain('template=');
        expect(decodeURIComponent(url)).not.toContain('\uFFFD');
      }
    }
  });

  it('survives half an emoji in anything the player typed or pasted', () => {
    const broken = { ...fields, note: `cut \uD83D here ${'x'.repeat(4000)}` };
    expect(issueLink(broken).url).toContain('template=wrong-number.yml');
    const sent = privateReport(broken, { ref: 'a', surface: 'desktop', contact: 'tenno\uDE42', picture: null });
    expect(sent.contact).toBe('tenno\uFFFD');
    for (const text of [sent.text, sent.contact!, commentText(broken)]) expect(() => encodeURIComponent(text)).not.toThrow();
    expect(privateReport(fields, { ref: 'a', surface: 'desktop', contact: `${'x'.repeat(63)}🙂`, picture: null }).contact).toBe('x'.repeat(63));
  });

  it('still offers GitHub when the filled-in link cannot be built', () => {
    vi.stubGlobal('URLSearchParams', class { constructor() { throw new Error('no link'); } });
    try {
      expect(issueLink(fields)).toEqual({ url: 'https://github.com/tennoworth/tennoworth/issues/new/choose', trimmed: true, stateLeftOut: false });
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
