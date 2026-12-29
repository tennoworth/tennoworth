import { expect, test, type Page } from '@playwright/test';


async function recordCalls(page: Page) {
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.reportCalls = [];
    w.__TAURI__.core.invoke = (command: string, args: any) => {
      if (['open_external_url', 'copy_report_picture', 'save_report', 'copy_text'].includes(command)) w.reportCalls.push({ command, args });
      if (command === 'open_external_url') return Promise.resolve(true);
      return original(command, args);
    };
  });
}
const calls = (page: Page) => page.evaluate(() => (window as any).reportCalls as { command: string; args: any }[]);

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} a marked row becomes a public issue with its figures, owned count included`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample');
    await expect(page.locator('.shell')).toBeVisible();
    await recordCalls(page);
    await page.setViewportSize({ width: 1360, height: 880 });
    const row = page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last();
    await row.scrollIntoViewIfNeeded();
    const trigger = page.locator('.sfoot').getByRole('button', { name: 'Send feedback', exact: true });
    await trigger.click();
    const point = page.getByRole('dialog', { name: 'Point at it' });
    await expect(point.getByRole('toolbar')).toBeVisible();
    const box = (await row.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    // The smallest region under the pointer is a cell; ] grows it to the row.
    await page.keyboard.press(']');
    await page.mouse.down(); await page.mouse.up();
    await expect(point.getByRole('toolbar')).toContainText('1 of 3 marked');
    await point.getByRole('button', { name: 'Review report' }).click();

    const review = page.locator('dialog.report-review');
    await expect(review.getByRole('img', { name: 'The picture that will be sent' })).toBeVisible();
    await expect(review.getByRole('checkbox', { name: /Other players' names are blacked out/ })).toBeChecked();
    const facts = review.getByRole('group', { name: /What the app knew/ });
    await expect(facts).toContainText('Mark 1 · Row · Arcane Energize');
    await expect(facts.getByRole('checkbox', { name: /^Own/ })).toBeChecked();
    await expect(review.getByRole('button', { name: 'Post on GitHub…' })).toBeDisabled();
    for (const [width, height] of [[1360, 880], [1200, 480], [960, 700]]) {
      await page.setViewportSize({ width, height });
      expect(await review.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await page.screenshot({ path: info.outputPath(`${theme}-${width}-${height}.png`) });
    }
    await review.getByRole('button', { name: 'Wrong number', exact: true }).click();
    await review.getByRole('textbox', { name: /Note/ }).fill('it sells for 7p in chat');
    await review.getByRole('button', { name: 'Post on GitHub…' }).click();

    await expect(review.getByRole('heading', { name: 'Finish on GitHub' })).toBeVisible();
    const sent = await calls(page);
    const opened = new URL(sent.find((c) => c.command === 'open_external_url')!.args.url);
    expect(opened.searchParams.get('template')).toBe('wrong-number.yml');
    expect(opened.searchParams.get('item')).toBe('Arcane Energize (arcane_energize)');
    expect(opened.searchParams.get('expected')).toBe('it sells for 7p in chat');
    expect(opened.searchParams.get('shown')).toContain('Low ask');
    expect(opened.searchParams.get('shown')).toContain('Own');
    expect(sent.find((c) => c.command === 'copy_report_picture')?.args.pngBase64.length).toBeGreaterThan(100);
    const saved = sent.find((c) => c.command === 'save_report')!.args;
    expect(saved.text).toContain('Price looks wrong: Arcane Energize (arcane_energize)');
    expect(saved.text).toContain('Own:');
    await review.getByRole('button', { name: 'Close' }).click();
    await expect(review).toBeHidden();
    await expect(point).toBeHidden();
    await expect(trigger).toBeFocused();
  });
}

test('a row menu reports that row, and an open report about the item can take the addition', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await recordCalls(page);
  const row = page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last();
  await row.click({ button: 'right' });
  const menu = page.getByRole('menu', { name: 'Report' });
  await expect(menu.getByRole('menuitem').first()).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(menu).toBeHidden();
  await row.click({ button: 'right' });
  await menu.getByRole('menuitem', { name: 'This price looks wrong' }).click();
  const review = page.locator('dialog.report-review');
  await expect(review.getByRole('button', { name: 'Wrong number', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(review).toContainText('#812');
  await review.getByRole('textbox', { name: /Note/ }).fill('still 7p in chat today');
  await review.getByRole('button', { name: 'Add to it instead' }).click();
  await expect(review.getByRole('heading', { name: 'Add to #812' })).toBeVisible();
  const sent = await calls(page);
  expect(sent.find((c) => c.command === 'open_external_url')!.args.url).toBe('https://github.com/tennoworth/tennoworth/issues/812');
  // A comment form cannot be prefilled, so the words go on the clipboard first and the picture second.
  expect(sent.some((c) => c.command === 'copy_report_picture')).toBe(false);
  const pasted = sent.find((c) => c.command === 'copy_text')!.args.text;
  expect(pasted).toContain('still 7p in chat today');
  expect(pasted).toMatch(/\| Low ask \| \d+ \|/);
  expect(sent.find((c) => c.command === 'save_report')!.args.text).toContain('issues/812');
  await expect(review.getByRole('listitem')).toHaveCount(4);
  await review.getByRole('button', { name: 'Copy picture', exact: true }).click();
  await expect(review).toContainText('Copied.');
  expect((await calls(page)).at(-1)!.command).toBe('copy_report_picture');
});

test('a refused text copy says so and never claims the note is on the clipboard', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.__TAURI__.core.invoke = (command: string, args: unknown) => command === 'copy_text' ? Promise.reject('no clipboard') : command === 'open_external_url' ? Promise.resolve(true) : original(command, args);
  });
  await page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last().click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'This price looks wrong' }).click();
  const review = page.locator('dialog.report-review');
  await review.getByRole('button', { name: 'Add to it instead' }).click();
  await expect(review).toContainText('Couldn’t copy the report');
  await expect(review).not.toContainText('are on your clipboard');
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} Something broke carries the app state beside the marks and the note`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=problem-history');
    await expect(page.locator('.shell')).toBeVisible();
    await recordCalls(page);
    await page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last().click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Report this row…' }).click();
    const review = page.locator('dialog.report-review');
    const state = review.getByTestId('report-state');
    await expect(state).toHaveCount(0);
    await review.getByRole('textbox', { name: /Note/ }).fill('the list froze');
    await review.getByRole('button', { name: 'Something broke', exact: true }).click();
    await state.getByText('Review app-state snapshot').click();
    // The keyboard goes on from the disclosure to the note, not back to the top.
    await state.locator('summary').focus();
    await page.keyboard.press('Tab');
    await expect(review.getByRole('textbox', { name: /Note/ })).toBeFocused();
    const shown = async () => JSON.parse((await state.locator('pre').textContent())!);
    await expect.poll(async () => (await shown()).signatures).toEqual(['storage.diagnostics_reset', 'scan.endpoint_rejected.403']);
    for (const [width, height] of [[1360, 880], [1200, 480], [960, 700], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await review.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await state.scrollIntoViewIfNeeded();
      await page.screenshot({ path: info.outputPath(`${theme}-state-${width}-${height}.png`) });
    }
    await state.getByRole('checkbox', { name: 'Include recent problems' }).uncheck();
    expect((await shown()).history).toBe('left_out');
    const reviewed = await shown();
    await review.getByRole('button', { name: 'Post on GitHub…' }).click();
    await expect(review.getByRole('heading', { name: 'Finish on GitHub' })).toBeVisible();
    const sent = await calls(page);
    const issue = new URL(sent.find((c) => c.command === 'open_external_url')!.args.url).searchParams;
    expect(issue.get('happened')).toBe('the list froze');
    expect(issue.get('attachments')).toContain('Arcane Energize');
    expect(issue.get('attachments')).toContain('scan.endpoint_rejected.403');
    expect(issue.get('attachments')).not.toContain('diagnostics_reset');
    const saved = sent.find((c) => c.command === 'save_report')!.args.text;
    expect(saved).toContain('the list froze');
    expect(JSON.parse(saved.split('```json\n')[1].split('\n```')[0])).toEqual(reviewed);
  });
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} a history too long for the link keeps its codes in the issue and offers the whole report`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=problem-history');
    await expect(page.locator('.shell')).toBeVisible();
    await page.evaluate(() => {
      const w = window as any;
      const original = w.__TAURI__.core.invoke;
      w.__TAURI__.core.invoke = async (command: string, args: unknown) => {
        const answer = await original(command, args);
        if (!Array.isArray(answer?.entries) || !('saved' in answer)) return answer;
        return { ...answer, entries: Array.from({ length: 150 }, (_, i) => ({ ...answer.entries[0], count: i + 1 })) };
      };
    });
    await recordCalls(page);
    await page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last().click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Report this row…' }).click();
    const review = page.locator('dialog.report-review');
    await review.getByRole('button', { name: 'Something broke', exact: true }).click();
    await review.getByRole('textbox', { name: /Note/ }).fill('the list froze');
    await review.getByRole('button', { name: 'Post on GitHub…' }).click();
    await expect(review).toContainText('the app-state snapshot is left out of the issue');
    const sent = await calls(page);
    const issue = new URL(sent.find((c) => c.command === 'open_external_url')!.args.url).searchParams;
    expect(issue.get('happened')).toBe('the list froze');
    expect(issue.get('attachments')).toContain('Arcane Energize');
    expect(issue.get('attachments')).toContain('scan.endpoint_rejected.403');
    expect(issue.get('attachments')).not.toContain('capturedAt');
    expect(sent.find((c) => c.command === 'save_report')!.args.text).toMatch(/"count": ?150/);
    await review.getByRole('button', { name: 'Copy the whole report' }).click();
    await expect(review).toContainText('Copied.');
    const copied = (await calls(page)).at(-1)!;
    expect(copied.command).toBe('copy_text');
    expect(copied.args.text).toContain('the list froze');
    expect(copied.args.text).toMatch(/"count": ?150/);
    for (const [width, height] of [[1200, 800], [1200, 480], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await review.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await page.screenshot({ path: info.outputPath(`${theme}-long-${width}-${height}.png`) });
    }
  });
}

test('nothing leaves before the review has shown the app state, and the wait ends by itself', async ({ page }, info) => {
  await page.goto('/?preview-desktop&sample=problem-history');
  await expect(page.locator('.shell')).toBeVisible();
  // One source never answers. Its 1.5 seconds end when the test says so.
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.__TAURI__.core.invoke = (command: string, args: unknown) => command === 'update_status' ? new Promise(() => {}) : original(command, args);
    const later = window.setTimeout.bind(window);
    w.timeUp = [];
    w.setTimeout = (run: () => void, ms?: number, ...rest: unknown[]) => ms === 1500 ? w.timeUp.push(run) : later(run, ms, ...rest);
  });
  await recordCalls(page);
  await page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last().click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Report this row…' }).click();
  const review = page.locator('dialog.report-review');
  await review.getByRole('button', { name: 'Something broke', exact: true }).click();
  const waiting = review.getByText('Reading the app state. The buttons work once all of it is shown.');
  await expect(waiting).toBeVisible();
  await page.screenshot({ path: info.outputPath('waiting.png') });
  const buttons = ['Send', 'Post on GitHub…', 'Save the report'].map((name) => review.getByRole('button', { name, exact: true }));
  for (const button of buttons) {
    await expect(button).toHaveAttribute('aria-disabled', 'true');
    await button.click({ force: true });
  }
  await expect(review.getByRole('checkbox', { name: 'Include recent problems' })).toHaveCount(0);
  // Leaving the app state out needs no wait.
  const include = review.getByRole('checkbox', { name: 'Include app-state snapshot with bug report' });
  await include.uncheck();
  // The status region is there before its words are, so they are read out.
  await expect(review.locator('footer p[role="status"]')).toHaveCSS('display', 'block');
  await expect(review.locator('footer p[role="status"]')).toBeEmpty();
  await expect(buttons[0]).not.toHaveAttribute('aria-disabled', 'true');
  await include.check();
  await expect(waiting).toBeVisible();
  await page.evaluate(() => (window as any).timeUp.forEach((run: () => void) => run()));
  await expect(waiting).toHaveCount(0);
  await expect(review.getByRole('checkbox', { name: 'Include recent problems' })).toBeVisible();
  const held = (await calls(page)).map((c) => c.command);
  for (const command of ['send_report', 'save_report', 'open_external_url']) expect(held).not.toContain(command);
  await buttons[1].click();
  await expect(review.getByRole('heading', { name: 'Finish on GitHub' })).toBeVisible();
  expect((await calls(page)).find((c) => c.command === 'save_report')!.args.text).toContain('storage.diagnostics_reset');
});

test('leaving the app state out sends none of it', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=problem-history');
  await expect(page.locator('.shell')).toBeVisible();
  await recordCalls(page);
  await page.locator('.sfoot').getByRole('button', { name: 'Send feedback', exact: true }).click();
  await page.getByRole('button', { name: 'Review report' }).click();
  const review = page.locator('dialog.report-review');
  await review.getByRole('button', { name: 'Something broke', exact: true }).click();
  await review.getByRole('checkbox', { name: 'Include app-state snapshot with bug report' }).uncheck();
  await expect(review.getByTestId('report-state').locator('pre')).toHaveCount(0);
  await review.getByRole('button', { name: 'Post on GitHub…' }).click();
  await expect(review.getByRole('heading', { name: 'Finish on GitHub' })).toBeVisible();
  for (const call of await calls(page)) expect(JSON.stringify(call.args)).not.toMatch(/Problem signatures|endpoint_rejected|"signatures/);
});

test('Escape leaves point mode and returns focus; Save the report needs no account', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await recordCalls(page);
  const trigger = page.locator('.sfoot').getByRole('button', { name: 'Send feedback', exact: true });
  await trigger.click();
  const point = page.getByRole('dialog', { name: 'Point at it' });
  await expect(point.getByRole('toolbar')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(point).toBeHidden();
  await expect(trigger).toBeFocused();

  await trigger.click();
  await point.getByRole('button', { name: 'Review report' }).click();
  const review = page.locator('dialog.report-review');
  // Without marks the picture is the whole window.
  await expect(review.getByRole('button', { name: 'Whole window' })).toHaveAttribute('aria-pressed', 'true');
  await review.getByRole('button', { name: 'Idea', exact: true }).click();
  await review.getByRole('button', { name: 'Save the report' }).click();
  await expect(review.getByRole('heading', { name: 'Saved' })).toBeVisible();
  const sent = await calls(page);
  expect(sent.some((c) => c.command === 'open_external_url')).toBe(false);
  expect(sent.find((c) => c.command === 'save_report')!.args.text).toContain('Idea');
});

test('without a picture, reporting goes straight to the review and says why', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.__TAURI__.core.invoke = (command: string, args: unknown) => command === 'capture_report_picture' ? Promise.reject(new Error('no capture')) : original(command, args);
  });
  await page.locator('.sfoot').getByRole('button', { name: 'Send feedback', exact: true }).click();
  const review = page.locator('dialog.report-review');
  await expect(review).toContainText('Couldn’t take a picture of the window');
  await expect(page.getByRole('dialog', { name: 'Point at it' }).getByRole('toolbar')).toHaveCount(0);
  await expect(review.getByRole('button', { name: 'Mark again' })).toHaveCount(0);
});

/** Answers each Send with the next status; 'hold' waits until released. */
async function inbox(page: Page, answers: (number | 'offline' | 'hold' | 'no picture')[]) {
  await page.evaluate((answers) => {
    const w = window as any;
    const original = (w.previewInvoke ??= w.__TAURI__.core.invoke);
    w.sentReports = []; w.savedReports = []; w.otherSends = []; w.holdSaves = false;
    w.__TAURI__.core.invoke = (command: string, args: any) => {
      if (command === 'open_external_url' || command === 'copy_report_picture' || command === 'copy_text') { w.otherSends.push(command); if (command === 'open_external_url') return Promise.resolve(true); }
      if (command === 'save_report') {
        w.savedReports.push(args);
        if (w.holdSaves) return new Promise((resolve, reject) => { w.releaseSave = (error?: string) => error ? reject(error) : resolve(original(command, args)); });
      }
      if (command !== 'send_report') return original(command, args);
      w.sentReports.push(args.report);
      const answer = answers.shift();
      if (answer === 'offline') return Promise.reject('Could not send the report.');
      if (answer === 'hold') return new Promise((resolve) => { w.releaseSend = (status: number) => resolve({ status, pictureLeftOut: false }); });
      return Promise.resolve(answer === 'no picture' ? { status: 204, pictureLeftOut: true } : { status: answer, pictureLeftOut: false });
    };
  }, answers);
}
const sentReports = (page: Page) => page.evaluate(() => (window as any).sentReports as any[]);
const savedReports = (page: Page) => page.evaluate(() => (window as any).savedReports as any[]);

async function reviewPrice(page: Page) {
  const row = page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last();
  await row.click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'This price looks wrong' }).click();
  const review = page.locator('dialog.report-review');
  await expect(review.getByRole('button', { name: 'Send', exact: true })).toBeEnabled();
  return review;
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} Send delivers the reviewed report privately and shows its code`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width: 1360, height: 880 });
    await page.goto('/?preview-desktop&sample');
    await expect(page.locator('.shell')).toBeVisible();
    await inbox(page, [204]);
    const review = await reviewPrice(page);
    expect(await sentReports(page)).toEqual([]);
    await expect(review).toContainText('Send is not public');
    await expect(review.getByRole('link', { name: 'How reports are handled' })).toHaveAttribute('href', /docs\/feedback-inbox\.md#who-can-read-it$/);
    await expect(review).toContainText('Post on GitHub is public');
    await review.getByRole('textbox', { name: /Note/ }).fill('it sells for 7p in chat');
    await review.getByRole('textbox', { name: /Discord name/ }).fill('tenno');
    await review.getByRole('checkbox', { name: /^Own/ }).uncheck();
    await review.getByRole('checkbox', { name: /^OS/ }).uncheck();
    for (const [width, height] of [[1360, 880], [1200, 480], [960, 700]]) {
      await page.setViewportSize({ width, height });
      expect(await review.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await expect(review.getByRole('button', { name: 'Send', exact: true })).toBeInViewport();
      await review.getByRole('textbox', { name: /Discord name/ }).scrollIntoViewIfNeeded();
      await expect(review.getByRole('textbox', { name: /Discord name/ })).toBeInViewport();
      await page.screenshot({ path: info.outputPath(`${theme}-send-${width}-${height}.png`) });
    }
    await review.getByRole('button', { name: 'Send', exact: true }).click();
    await expect(review.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
    const [sent, ...more] = await sentReports(page);
    expect(more).toEqual([]);
    expect(sent).toMatchObject({ v: 1, kind: 'wrong', surface: 'desktop', item: 'arcane_energize', contact: 'tenno', os: null });
    expect(sent.ref).toMatch(/^[0-9a-f]{64}$/);
    expect(sent.text).toContain('it sells for 7p in chat');
    expect(sent.text).toContain('Low ask:');
    expect(sent.text).not.toMatch(/Own:|OS:|tenno\b/);
    expect(sent.picture.length).toBeGreaterThan(100);
    await expect(review).toContainText(sent.ref.slice(0, 8));
    // Private: nothing is copied, opened or written elsewhere.
    expect(await page.evaluate(() => (window as any).otherSends)).toEqual([]);
    expect(await savedReports(page)).toEqual([]);
    await page.screenshot({ path: info.outputPath(`${theme}-sent.png`) });
    await expect(review.getByRole('button', { name: 'Open Discord' })).toBeFocused();
  });
}

test('a failed Send keeps the report, saves a copy and sends the same report again', async ({ page }, info) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, ['offline', 503, 429, 204]);
  const review = await reviewPrice(page);
  await review.getByRole('textbox', { name: /Note/ }).fill('first note');
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(review.locator('p.err')).toContainText('Couldn’t confirm that the report arrived');
  await expect(review.locator('p.err')).toContainText('No picture makes the report much smaller. A copy is saved at /home/tenno/Documents/TennoWorth/reports/');
  await expect(review.getByRole('textbox', { name: /Note/ })).toHaveValue('first note');
  await expect(review.getByRole('button', { name: 'Post on GitHub…' })).toBeEnabled();
  const again = review.getByRole('button', { name: 'Send again' });
  await expect(again).toBeFocused();
  await page.screenshot({ path: info.outputPath('failed.png') });
  // The same report writes one copy; a changed one writes another.
  await again.click();
  await expect.poll(async () => (await sentReports(page)).length).toBe(2);
  await expect(again).toBeVisible();
  expect(await savedReports(page)).toHaveLength(1);
  await review.getByRole('textbox', { name: /Note/ }).fill('second note');
  await again.click();
  await expect(review.locator('p.err')).toContainText('can’t take more reports right now');
  expect(await savedReports(page)).toHaveLength(2);
  await again.click();
  await expect(review.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  const refs = (await sentReports(page)).map((report) => report.ref);
  expect(new Set(refs).size).toBe(1);
  await review.getByRole('button', { name: 'Close' }).click();
  await inbox(page, [204]);
  const next = await reviewPrice(page);
  await expect(next.getByRole('textbox', { name: /Discord name/ })).toHaveValue('');
  await next.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(next.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  expect((await sentReports(page))[0].ref).not.toBe(refs[0]);
});

test('closing while a report is on its way neither loses it nor holds up the next one', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, ['hold', 204]);
  const review = await reviewPrice(page);
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(review.getByRole('button', { name: 'Sending…' })).toBeVisible();
  await expect(review.getByRole('button', { name: 'Mark again' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(review).toBeHidden();
  const next = await reviewPrice(page);
  await page.evaluate(() => (window as any).releaseSend(503));
  await expect.poll(async () => (await savedReports(page)).length).toBe(1);
  await expect(next.locator('p.err')).toHaveCount(0);
  // The answer about the closed report stays until the player dismisses it.
  const told = next.locator('.toast.error').filter({ hasText: 'the report you closed arrived. A copy is saved at /home/tenno/Documents/TennoWorth/reports/' });
  await expect(told).toBeVisible();
  const [box, send] = [(await told.boundingBox())!, (await next.getByRole('button', { name: 'Send', exact: true }).boundingBox())!];
  expect(box.y + box.height).toBeLessThan(send.y);
  await next.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(next.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
});

test('Something broke sends the app state only while it is ticked', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, [503, 204]);
  const review = await reviewPrice(page);
  await review.getByRole('button', { name: 'Something broke', exact: true }).click();
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(review.locator('p.err')).toBeVisible();
  await review.getByRole('checkbox', { name: 'Include app-state snapshot with bug report' }).uncheck();
  await review.getByRole('button', { name: 'No picture' }).click();
  await review.getByRole('button', { name: 'Send again' }).click();
  await expect(review.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  const [whole, less] = await sentReports(page);
  expect(whole.text).toContain('"schema": 3');
  expect(less.text).not.toContain('"schema"');
  expect(less.picture).toBeNull();
});

test('a report kept without its picture says so and points to the saved copy', async ({ page }, info) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, [503, 'no picture']);
  const review = await reviewPrice(page);
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await review.getByRole('button', { name: 'Send again' }).click();
  await expect(review.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  await expect(review).toContainText('The picture did not fit and was not sent.');
  await expect(review).toContainText(/picture included, is saved at \/home\/tenno\/Documents\/TennoWorth\/reports\/.+\.png/);
  await expect(review.locator('p.err')).toHaveCount(0);
  // The failed press already saved this report; it is not written twice.
  const saved = await savedReports(page);
  expect(saved).toHaveLength(1);
  expect(saved[0].pngBase64.length).toBeGreaterThan(100);
  await page.screenshot({ path: info.outputPath('sent-without-picture.png') });

  await review.getByRole('button', { name: 'Close' }).click();
  await inbox(page, ['no picture']);
  const next = await reviewPrice(page);
  await next.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(next).toContainText('The picture did not fit and was not sent.');
  expect(await savedReports(page)).toHaveLength(1);
});

test('a report closed while its picture is prepared is sent whole, never mixed with the next', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, [204, 204]);
  const review = await reviewPrice(page);
  await review.getByRole('textbox', { name: /Note/ }).fill('first note');
  // Hold the picture's encoding until the next report is open.
  await page.evaluate(() => {
    const original = HTMLCanvasElement.prototype.toBlob;
    HTMLCanvasElement.prototype.toBlob = function (done, ...rest) {
      HTMLCanvasElement.prototype.toBlob = original;
      (window as any).releasePicture = () => original.call(this, done, ...rest);
    };
  });
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect.poll(() => page.evaluate(() => typeof (window as any).releasePicture)).toBe('function');
  await page.keyboard.press('Escape');
  const next = await reviewPrice(page);
  await next.getByRole('textbox', { name: /Note/ }).fill('second note');
  await page.evaluate(() => (window as any).releasePicture());
  await expect.poll(async () => (await sentReports(page)).length).toBe(1);
  await next.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(next.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  const [first, second] = await sentReports(page);
  expect(first.text).toContain('first note');
  expect(second.text).toContain('second note');
  expect(first.ref).not.toBe(second.ref);
});

const EMOJI_NOTE = 'Цена 🙂 не та 🎉. ';

test('a long note with emoji is saved and answered whatever the inbox says', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  for (let shift = 0; shift < 4; shift += 1) {
    const note = `${'я'.repeat(shift)}${EMOJI_NOTE.repeat(70)}`;
    await inbox(page, [503, 'no picture']);
    const review = await reviewPrice(page);
    await review.getByRole('textbox', { name: /Note/ }).fill(note);
    await review.getByRole('button', { name: 'Send', exact: true }).click();
    await expect(review.locator('p.err')).toContainText('A copy is saved at');
    expect((await savedReports(page))[0].text).toContain(note.trim());
    await review.getByRole('button', { name: 'Send again' }).click();
    await expect(review).toContainText('The picture did not fit and was not sent.');
    await review.getByRole('button', { name: 'Close' }).click();
  }
});

test('an edited resend is not called sent when the earlier version was kept', async ({ page }, info) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, [503, 409, 204]);
  const review = await reviewPrice(page);
  await review.getByRole('textbox', { name: /Note/ }).fill('first note');
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(review.locator('p.err')).toContainText('Couldn’t confirm');
  await review.getByRole('textbox', { name: /Note/ }).fill('corrected note');
  await review.getByRole('button', { name: 'Send again' }).click();
  const code = (await sentReports(page))[0].ref.slice(0, 8);
  await expect(review.locator('p.err')).toContainText(`This report already arrived, with the code ${code}, but maybe without your last changes.`);
  await expect(review.getByRole('textbox', { name: /Note/ })).toHaveValue('corrected note');
  await page.screenshot({ path: info.outputPath('earlier.png') });
  await review.getByRole('button', { name: 'Send again' }).click();
  await expect(review.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  const [first, second, third] = await sentReports(page);
  expect(second.ref).toBe(first.ref);
  expect(third.ref).not.toBe(first.ref);
  expect(third.text).toContain('corrected note');
});

test('an unchanged resend that was already kept counts as sent, and only a picture is blamed for a slow upload', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, [408, 409, 408]);
  const review = await reviewPrice(page);
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(review.locator('p.err')).toContainText('No picture makes the report much smaller');
  await review.getByRole('button', { name: 'Send again' }).click();
  await expect(review.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  await review.getByRole('button', { name: 'Close' }).click();
  await page.evaluate(() => { (window as any).sentReports = []; });
  const next = await reviewPrice(page);
  await next.getByRole('button', { name: 'No picture' }).click();
  await next.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(next.locator('p.err')).toContainText('Couldn’t confirm');
  await expect(next.locator('p.err')).not.toContainText('No picture');
});

for (const button of ['Post on GitHub…', 'Save the report']) {
  test(`closing the review during ${button} leaves reporting working and the next report alone`, async ({ page }) => {
    await page.goto('/?preview-desktop&sample');
    await expect(page.locator('.shell')).toBeVisible();
    await inbox(page, [204]);
    const hold = () => page.evaluate(() => { (window as any).holdSaves = true; (window as any).releaseSave = undefined; });
    const held = () => expect.poll(() => page.evaluate(() => typeof (window as any).releaseSave)).toBe('function');
    const review = await reviewPrice(page);
    await hold();
    await review.getByRole('button', { name: button }).click();
    await held();
    await expect(review.getByRole('button', { name: 'Mark again' })).toBeDisabled();
    await page.keyboard.press('Escape');
    await page.evaluate(() => (window as any).releaseSave());
    await page.waitForTimeout(100);
    // Reporting still opens, and the next report keeps its place and its note.
    const next = await reviewPrice(page);
    await hold();
    await next.getByRole('button', { name: button }).click();
    await held();
    await page.evaluate(() => { (window as any).releaseEarlier = (window as any).releaseSave; });
    await page.keyboard.press('Escape');
    const last = await reviewPrice(page);
    await last.getByRole('textbox', { name: /Note/ }).fill('the last note');
    await page.evaluate(() => (window as any).releaseEarlier('No space left on device'));
    // A save that failed after closing is said, over the report now open.
    await expect(last.locator('.toast.error')).toContainText('Couldn’t save the report you closed: No space left on device');
    await expect(last.locator('.toast.error')).toBeVisible();
    await expect(last.locator('p.err')).toHaveCount(0);
    await expect(last.getByRole('textbox', { name: /Note/ })).toHaveValue('the last note');
    // Closing cancels a post: no browser opens and nothing reaches the clipboard.
    expect(await page.evaluate(() => (window as any).otherSends)).toEqual([]);
    await last.getByRole('button', { name: 'Send', exact: true }).click();
    await expect(last.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  });
}

test('a save asked for just before closing is still made', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, []);
  const review = await reviewPrice(page);
  await page.evaluate(() => {
    const original = HTMLCanvasElement.prototype.toBlob;
    HTMLCanvasElement.prototype.toBlob = function (done, ...rest) { (window as any).releasePicture = () => original.call(this, done, ...rest); };
  });
  await review.getByRole('button', { name: 'Save the report' }).click();
  await expect.poll(() => page.evaluate(() => typeof (window as any).releasePicture)).toBe('function');
  await page.keyboard.press('Escape');
  await page.evaluate(() => (window as any).releasePicture());
  await expect.poll(async () => (await savedReports(page)).length).toBe(1);
});

test('closed reports say what the inbox answered, one under the other and clear of other messages', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, ['hold', 'hold', 503, 'hold']);
  const sendAndClose = async (review: Awaited<ReturnType<typeof reviewPrice>>, status: number) => {
    const before = (await sentReports(page)).length;
    await review.getByRole('button', { name: /^Send/ }).click();
    await expect.poll(async () => (await sentReports(page)).length).toBe(before + 1);
    await page.keyboard.press('Escape');
    await page.evaluate((status) => (window as any).releaseSend(status), status);
  };
  await sendAndClose(await reviewPrice(page), 400);
  await expect(page.locator('.toast')).toHaveCount(1);
  await sendAndClose(await reviewPrice(page), 429);
  await expect(page.locator('.toast')).toHaveCount(2);
  const edited = await reviewPrice(page);
  await edited.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(edited.locator('p.err')).toBeVisible();
  await edited.getByRole('textbox', { name: /Note/ }).fill('corrected');
  await sendAndClose(edited, 409);
  const code = (await sentReports(page)).at(-1)!.ref.slice(0, 8);
  const told = page.locator('.toast.error');
  await expect(told).toHaveText([
    /^TennoWorth couldn’t accept the report you closed\. A copy is saved at .+\.png\./,
    /^TennoWorth can’t take more reports right now, so the report you closed did not arrive\. A copy is saved at/,
    new RegExp(`^The report you closed already arrived, with the code ${code}, but maybe without your last changes\\. A copy is saved at`),
  ]);
  // Each view keeps its own messages in the bottom corner.
  for (const [width, height] of [[1280, 720], [960, 480]]) {
    await page.setViewportSize({ width, height });
    const stack = (await page.locator('.toast-stack.top').boundingBox())!;
    expect(stack.y + stack.height).toBeLessThan(height * 0.7);
    await expect(told.first()).toBeInViewport();
  }
  await told.first().getByRole('button', { name: 'Dismiss' }).click();
  await expect(told).toHaveCount(2);
});

test('a report that arrives after it was closed gives its code', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, ['hold']);
  const review = await reviewPrice(page);
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect.poll(async () => (await sentReports(page)).length).toBe(1);
  await page.keyboard.press('Escape');
  await page.evaluate(() => (window as any).releaseSend(204));
  await expect(page.locator('.toast.success')).toContainText(`The report you closed arrived, with the code ${(await sentReports(page))[0].ref.slice(0, 8)}.`);
  expect(await savedReports(page)).toEqual([]);
});

test('the steps say the form opened only when it did, and their numbers are whole', async ({ page }, info) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await page.evaluate(() => {
    const w = window as any, original = w.__TAURI__.core.invoke;
    w.browserOpens = false;
    w.__TAURI__.core.invoke = (command: string, args: any) => command === 'open_external_url' ? Promise.resolve(w.browserOpens) : original(command, args);
  });
  const review = await reviewPrice(page);
  await review.getByRole('button', { name: 'Post on GitHub…' }).click();
  const steps = review.locator('.steps li');
  await expect(steps.first()).toHaveText('Open the link below in your browser. If you copy it, press Copy picture again before you paste on GitHub.');
  await expect(review).not.toContainText('opened in your browser');
  await expect(review.getByLabel('Issue link')).toHaveValue(/issues\/new/);
  // The body clips what stands left of it, so the list's own indent must hold the number.
  expect(await review.locator('.steps').evaluate((list) => {
    const style = getComputedStyle(list), ctx = document.createElement('canvas').getContext('2d')!;
    ctx.font = `${style.fontSize} ${style.fontFamily}`;
    return parseFloat(style.paddingLeft) - ctx.measureText('3. ').width;
  })).toBeGreaterThanOrEqual(0);
  await page.screenshot({ path: info.outputPath('no-browser.png') });
  await page.evaluate(() => { (window as any).browserOpens = true; });
  await review.getByRole('button', { name: 'Try again' }).click();
  await expect(steps.first()).toContainText('The issue form opened in your browser');
  await expect(review.getByLabel('Issue link')).toHaveCount(0);
  await expect(review.getByRole('button', { name: 'Open it again' })).toBeVisible();
});

// The preview has no transparent window, so the test turns the frame on.
for (const theme of ['dark', 'light'] as const) test(`${theme} on Linux a report stays inside the window and leaves its transparent margin out`, async ({ page }, info) => {
  await page.emulateMedia({ colorScheme: theme });
  await page.setViewportSize({ width: 1228, height: 908 });
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last()).toBeVisible();
  await page.evaluate(() => {
    document.documentElement.setAttribute('data-window-inset', '');
    const w = window as any, original = w.__TAURI__.core.invoke;
    w.__TAURI__.core.invoke = (command: string, args: any) => {
      if (command !== 'capture_report_picture') return original(command, args);
      const canvas = document.createElement('canvas'), app = document.getElementById('app')!.getBoundingClientRect();
      canvas.width = innerWidth; canvas.height = innerHeight;
      const ctx = canvas.getContext('2d')!;
      ctx.fillStyle = '#ff0000'; ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.fillStyle = '#0000ff'; ctx.fillRect(app.x, app.y, app.width, app.height);
      return new Promise((resolve) => canvas.toBlob((blob) => blob!.arrayBuffer().then(resolve), 'image/png'));
    };
  });
  const app = (await page.locator('#app').boundingBox())!;
  const cell = (await page.locator('main .scroll tbody tr[data-report-item="arcane_energize"] td').first().boundingBox())!;
  await page.getByRole('button', { name: 'Send feedback' }).first().click();
  const point = page.locator('dialog.report-point');
  await expect(point.locator('.point-bar')).toBeVisible();
  expect(await point.boundingBox()).toEqual(app);
  await page.mouse.move(cell.x + cell.width / 2, cell.y + cell.height / 2);
  const hover = (await point.locator('.hover').boundingBox())!;
  expect(Math.abs(hover.x - cell.x)).toBeLessThan(1);
  expect(Math.abs(hover.y - cell.y)).toBeLessThan(1);
  await page.screenshot({ path: info.outputPath('point.png') });
  await point.getByRole('button', { name: 'Review report' }).click();
  const review = page.locator('dialog.report-review');
  const box = (await review.boundingBox())!;
  expect([box.y, box.height, box.x + box.width]).toEqual([app.y, app.height, app.x + app.width]);
  await expect(review.locator('.fact', { hasText: 'Window' }).first()).toContainText(`${app.width} × ${app.height}`);
  const picture = await review.locator('canvas').evaluate((canvas: HTMLCanvasElement) => {
    const { data } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
    let margin = 0;
    for (let i = 0; i < data.length; i += 4) if (data[i] === 255 && data[i + 2] === 0) margin += 1;
    return { size: [canvas.width, canvas.height], margin };
  });
  expect(picture).toEqual({ size: [app.width, app.height], margin: 0 });
  await page.screenshot({ path: info.outputPath('review.png') });
});

for (const theme of ['dark', 'light'] as const) test(`${theme} at the smallest height a failed Send keeps No picture within reach`, async ({ page }, info) => {
  await page.emulateMedia({ colorScheme: theme });
  await page.setViewportSize({ width: 1200, height: 480 });
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('.shell')).toBeVisible();
  await inbox(page, ['offline', 204]);
  const review = await reviewPrice(page);
  await review.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(review.locator('p.err')).toContainText('No picture makes the report much smaller');
  const without = review.locator('footer').getByRole('button', { name: 'No picture' });
  await expect(without).toBeInViewport({ ratio: 1 });
  await expect(without).toHaveAttribute('aria-pressed', 'false');
  await without.click();
  await expect(without).toHaveAttribute('aria-pressed', 'true');
  await page.screenshot({ path: info.outputPath('short-failed.png') });
  await review.getByRole('button', { name: 'Send again' }).click();
  await expect(review.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  const [first, second] = await sentReports(page);
  expect(first.picture).toBeTruthy();
  expect(second.picture).toBeNull();
});
