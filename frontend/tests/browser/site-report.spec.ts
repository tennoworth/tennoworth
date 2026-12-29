import { expect, test, type Page } from '@playwright/test';

async function openReports(page: Page, slug: string) {
  await page.route('**/open-reports.json', (route) => route.fulfill({ json: { generated: '2026-12-21T00:00:00Z', items: { [slug]: [{ number: 812, opened: '2026-12-19' }] } } }));
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} a market row is reported from the site with its figures`, async ({ page, context, browserName }, info) => {
    if (browserName === 'chromium') await context.grantPermissions(['clipboard-read', 'clipboard-write']);
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/');
    const row = page.locator('main tbody tr[data-report-item]').first();
    await expect(row).toBeVisible();
    const slug = (await row.getAttribute('data-report-item'))!;
    const name = (await row.getAttribute('data-report-name'))!;
    await openReports(page, slug);
    // The market link keeps the browser's own menu (open in a new tab, copy).
    await page.locator('.side .go a').first().click({ button: 'right' });
    await expect(page.locator('dialog.site-report')).toBeHidden();
    await row.locator('td').nth(1).click({ button: 'right' });
    const sheet = page.locator('dialog.site-report');
    await expect(sheet.getByRole('heading', { name: `Report · ${name}` })).toBeVisible();
    await expect(sheet.getByRole('button', { name: 'Wrong number', exact: true })).toHaveAttribute('aria-pressed', 'true');
    await expect(sheet).toContainText('#812');
    await expect(sheet.getByRole('link', { name: 'How reports are handled' })).toHaveAttribute('href', /docs\/feedback-inbox\.md#who-can-read-it$/);
    await expect(sheet).toContainText(`Price looks wrong: ${name}`);
    await sheet.getByRole('textbox', { name: /Note/ }).fill('sells for 7p');
    const link = new URL((await sheet.getByRole('link', { name: 'Post on GitHub…' }).getAttribute('href'))!);
    expect(link.searchParams.get('template')).toBe('wrong-number.yml');
    expect(link.searchParams.get('item')).toBe(`${name} (${slug})`);
    expect(link.searchParams.get('surface')).toBe('Website');
    expect(link.searchParams.get('expected')).toBe('sells for 7p');
    expect(link.searchParams.get('shown')).toContain('| Price |');
    for (const [width, height] of [[1440, 900], [390, 700], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await sheet.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await page.screenshot({ path: info.outputPath(`${theme}-${width}-${height}.png`) });
    }
    await sheet.getByRole('button', { name: 'Copy report' }).click();
    await expect(sheet).toContainText('Copied.');
    if (browserName === 'chromium') expect(await page.evaluate(() => navigator.clipboard.readText())).toContain(`Price looks wrong: ${name} (${slug})`);
    await page.keyboard.press('Escape');
    await expect(sheet).toBeHidden();
  });
}

test('a long press on a phone opens the same sheet, and the next tap still works', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto('/');
  const row = page.locator('main tbody tr[data-report-item]').first();
  await expect(row).toBeVisible();
  const cell = row.locator('td').nth(1);
  const box = (await cell.boundingBox())!;
  const at = { clientX: box.x + 5, clientY: box.y + 5, pointerType: 'touch', bubbles: true, isPrimary: true };
  await cell.dispatchEvent('pointerdown', at);
  await page.waitForTimeout(700);
  await cell.dispatchEvent('pointerup', at);
  const sheet = page.locator('dialog.site-report');
  await expect(sheet).toBeVisible();
  // Android sends no click after a long press: the next tap must not be eaten.
  await sheet.getByRole('button', { name: 'Cancel' }).click();
  await expect(sheet).toBeHidden();
});

test('the footer opens the report for a typed item, for keyboard and screen-reader visitors', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('main tbody tr[data-report-item]').first()).toBeVisible();
  const open = page.getByRole('button', { name: 'Report a wrong price' });
  await open.focus();
  await page.keyboard.press('Enter');
  const sheet = page.locator('dialog.site-report');
  await expect(sheet.getByRole('heading', { name: 'Report a wrong price' })).toBeVisible();
  await expect(sheet.getByRole('textbox', { name: 'Item' })).toBeFocused();
  // A typed name the snapshot knows becomes the item, with its figures.
  const row = page.locator('main tbody tr[data-report-item]').first();
  const slug = (await row.getAttribute('data-report-item'))!;
  const name = (await row.getAttribute('data-report-name'))!;
  await sheet.getByRole('textbox', { name: 'Item' }).fill(`  ${name.toLowerCase().replace(' ', '  ')} `);
  const link = new URL((await sheet.getByRole('link', { name: 'Post on GitHub…' }).getAttribute('href'))!);
  expect(link.searchParams.get('item')).toBe(`${name} (${slug})`);
  // What goes into the issue is what the sheet shows, and can be unticked.
  await expect(sheet.getByRole('checkbox', { name: /^Price/ })).toBeChecked();
  expect(link.searchParams.get('shown')).toContain('| Price |');
  expect(link.searchParams.get('shown')).not.toContain('Row · ');
  await sheet.getByRole('textbox', { name: 'Item' }).fill('Not an item');
  const loose = new URL((await sheet.getByRole('link', { name: 'Post on GitHub…' }).getAttribute('href'))!);
  expect(loose.searchParams.get('item')).toBe('Not an item');
  await page.keyboard.press('Escape');
  await expect(open).toBeFocused();
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} the site sends a report privately, and a failed one can be sent again`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    const sent: any[] = [];
    const answers = ['offline', 429, 204] as const;
    await page.route('**/api/feedback/report', async (route) => {
      sent.push(route.request().postDataJSON());
      const answer = answers[sent.length - 1];
      await (answer === 'offline' ? route.abort() : route.fulfill({ status: answer }));
    });
    await page.goto('/');
    const row = page.locator('main tbody tr[data-report-item]').first();
    await expect(row).toBeVisible();
    const slug = (await row.getAttribute('data-report-item'))!;
    await row.locator('td').nth(1).click({ button: 'right' });
    const sheet = page.locator('dialog.site-report');
    await sheet.getByRole('textbox', { name: /Note/ }).fill('sells for 7p');
    await sheet.getByRole('textbox', { name: /Discord name/ }).fill('tenno');
    // Everything that goes is on the sheet and can be left out.
    await sheet.getByRole('checkbox', { name: /^Window/ }).uncheck();
    for (const [width, height] of [[1440, 900], [390, 700], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await sheet.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await sheet.getByRole('button', { name: 'Send', exact: true }).scrollIntoViewIfNeeded();
      await page.screenshot({ path: info.outputPath(`${theme}-send-${width}-${height}.png`) });
    }
    expect(sent).toEqual([]);
    await sheet.getByRole('button', { name: 'Send', exact: true }).click();
    await expect(sheet.getByRole('alert')).toContainText('Couldn’t confirm that the report arrived');
    const again = sheet.getByRole('button', { name: 'Send again' });
    await again.click();
    await expect(sheet.getByRole('alert')).toContainText('can’t take more reports right now');
    await expect(sheet.getByRole('textbox', { name: /Note/ })).toHaveValue('sells for 7p');
    await again.click();
    await expect(sheet.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
    await expect(sheet.getByRole('button', { name: 'Close' })).toBeFocused();
    await expect(sheet).toContainText(sent[0].ref.slice(0, 8));
    expect(new Set(sent.map((report) => report.ref)).size).toBe(1);
    expect(sent[2]).toMatchObject({ v: 1, kind: 'wrong', surface: 'website', os: null, item: slug, contact: 'tenno', picture: null });
    expect(sent[2].text).toContain('sells for 7p');
    expect(sent[2].text).toContain('Page: /');
    expect(sent[2].text).not.toMatch(/Window:|github/i);
    await page.screenshot({ path: info.outputPath(`${theme}-sent.png`) });
    await sheet.getByRole('button', { name: 'Close' }).click();
    await expect(sheet).toBeHidden();
  });
}

test('Enter in a field of the site report neither sends nor closes it', async ({ page }) => {
  let sends = 0;
  await page.route('**/api/feedback/report', (route) => { sends += 1; return route.fulfill({ status: 204 }); });
  await page.goto('/');
  await expect(page.locator('main tbody tr[data-report-item]').first()).toBeVisible();
  await page.getByRole('button', { name: 'Report a wrong price' }).click();
  const sheet = page.locator('dialog.site-report');
  await sheet.getByRole('textbox', { name: 'Item' }).fill('Not an item');
  await page.keyboard.press('Enter');
  await expect(sheet).toBeVisible();
  expect(sends).toBe(0);
});

test('the site sheet stays open until the answer arrives, however it is closed', async ({ page }) => {
  let release!: () => void;
  const held = new Promise<void>((resolve) => { release = resolve; });
  await page.route('**/api/feedback/report', async (route) => { await held; await route.fulfill({ status: 503 }); });
  await page.goto('/');
  await expect(page.locator('main tbody tr[data-report-item]').first()).toBeVisible();
  await page.getByRole('button', { name: 'Report a wrong price' }).click();
  const sheet = page.locator('dialog.site-report');
  await sheet.getByRole('textbox', { name: /Note/ }).fill('sells for 7p');
  await sheet.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(sheet.getByRole('button', { name: 'Sending…' })).toBeVisible();
  // A browser may close the sheet on a second Escape whatever the page asks.
  for (let press = 0; press < 3; press += 1) await page.keyboard.press('Escape');
  await expect(sheet).toBeVisible();
  for (const name of ['Close', 'Cancel']) await sheet.getByRole('button', { name }).click({ force: true });
  await expect(sheet).toBeVisible();
  release();
  await expect(sheet.getByRole('alert')).toContainText('Couldn’t confirm that the report arrived');
  await expect(sheet.getByRole('textbox', { name: /Note/ })).toHaveValue('sells for 7p');
  await page.keyboard.press('Escape');
  await expect(sheet).toBeHidden();
});

test('the site keeps an edited note whose earlier version arrived, and a long note with emoji', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const sent: any[] = [];
  const answers = [503, 409, 204];
  await page.route('**/api/feedback/report', (route) => { sent.push(route.request().postDataJSON()); return route.fulfill({ status: answers[sent.length - 1] }); });
  await page.goto('/');
  await expect(page.locator('main tbody tr[data-report-item]').first()).toBeVisible();
  await page.getByRole('button', { name: 'Report a wrong price' }).click();
  const sheet = page.locator('dialog.site-report');
  const note = sheet.getByRole('textbox', { name: /Note/ });
  for (let shift = 0; shift < 6; shift += 1) {
    await note.fill(`${'я'.repeat(shift)}${'Цена 🙂 не та 🎉. '.repeat(70)}`);
    await expect(sheet.getByRole('link', { name: 'Post on GitHub…' })).toHaveAttribute('href', /template=wrong-number\.yml/);
  }
  expect(errors).toEqual([]);
  await note.fill('first note');
  await sheet.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(sheet.getByRole('alert')).toContainText('Couldn’t confirm');
  await note.fill('corrected note');
  await sheet.getByRole('button', { name: 'Send again' }).click();
  await expect(sheet.getByRole('alert')).toContainText(`already arrived, with the code ${sent[0].ref.slice(0, 8)}, but maybe without your last changes.`);
  await sheet.getByRole('button', { name: 'Send again' }).click();
  await expect(sheet.getByRole('heading', { name: 'Sent', exact: true })).toBeVisible();
  expect(sent[1].ref).toBe(sent[0].ref);
  expect(sent[2].ref).not.toBe(sent[0].ref);
  expect(sent[2].text).toContain('corrected note');
});
