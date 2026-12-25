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
