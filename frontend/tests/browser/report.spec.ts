import { expect, test, type Page } from '@playwright/test';


async function recordCalls(page: Page) {
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.reportCalls = [];
    w.__TAURI__.core.invoke = (command: string, args: any) => {
      if (['open_external_url', 'copy_report_picture', 'save_report'].includes(command)) w.reportCalls.push({ command, args });
      if (command === 'open_external_url') return Promise.resolve(true);
      return original(command, args);
    };
  });
}
const calls = (page: Page) => page.evaluate(() => (window as any).reportCalls as { command: string; args: any }[]);

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} a marked row becomes a public issue with its figures and without the inventory`, async ({ page }, info) => {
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
    await expect(review.getByRole('checkbox', { name: /Inventory is blacked out/ })).toBeChecked();
    const facts = review.getByRole('group', { name: /What the app knew/ });
    await expect(facts).toContainText('Mark 1 · Row · Arcane Energize');
    await expect(facts.getByRole('checkbox', { name: /^Own/ })).toBeDisabled();
    await expect(facts).toContainText('hidden (inventory)');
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
    expect(opened.searchParams.get('shown')).not.toMatch(/Own|Stack value/);
    expect(sent.find((c) => c.command === 'copy_report_picture')?.args.pngBase64.length).toBeGreaterThan(100);
    const saved = sent.find((c) => c.command === 'save_report')!.args;
    expect(saved.text).toContain('Price looks wrong: Arcane Energize (arcane_energize)');
    expect(saved.text).not.toMatch(/Own:|Stack value:/);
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
  await review.getByRole('button', { name: 'Add to it instead' }).click();
  await expect(review.getByRole('heading', { name: 'Add to #812' })).toBeVisible();
  const opened = (await calls(page)).find((c) => c.command === 'open_external_url')!.args.url;
  expect(opened).toBe('https://github.com/tennoworth/tennoworth/issues/812');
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
