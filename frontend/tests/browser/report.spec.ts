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
    await expect(review.getByRole('img', { name: 'The picture that will be posted' })).toBeVisible();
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

test('a post pressed while the app state is still being read goes out with what was read', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=problem-history');
  await expect(page.locator('.shell')).toBeVisible();
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.__TAURI__.core.invoke = (command: string, args: unknown) => command === 'update_status' ? new Promise(() => {}) : original(command, args);
  });
  await recordCalls(page);
  await page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last().click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Report this row…' }).click();
  const review = page.locator('dialog.report-review');
  await review.getByRole('button', { name: 'Something broke', exact: true }).click();
  await review.getByRole('button', { name: 'Post on GitHub…' }).click();
  await expect(review.getByRole('heading', { name: 'Finish on GitHub' })).toBeVisible();
  expect((await calls(page)).find((c) => c.command === 'save_report')!.args.text).toContain('storage.diagnostics_reset');

  // Closing it in that moment is a cancel: nothing opens or saves afterwards.
  await review.getByRole('button', { name: 'Close' }).click();
  await page.evaluate(() => { (window as any).reportCalls = []; });
  await page.locator('main .scroll tbody tr[data-report-item="arcane_energize"]').last().click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Report this row…' }).click();
  await review.getByRole('button', { name: 'Something broke', exact: true }).click();
  await review.getByRole('button', { name: 'Post on GitHub…' }).click();
  await page.keyboard.press('Escape');
  await expect(review).toBeHidden();
  await page.waitForTimeout(2000);
  expect(await calls(page)).toEqual([]);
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
