import { expect, test } from '@playwright/test';

const CRASHED = '/?preview-desktop&sample=crash';

test('a crash notice opens the normal report and leaves focus in the view', async ({ page }) => {
  await page.goto(CRASHED);
  const notice = page.getByTestId('crash-notice');
  await notice.getByRole('button', { name: 'Review report' }).click();
  const dialog = page.getByRole('dialog', { name: 'Send feedback' });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText('crash.panic', { exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toBeHidden();
  await expect(notice).toBeHidden();
  expect(await page.evaluate(() => document.activeElement?.closest('main')?.id)).toBe('workspace');
});

test('a view that cannot be drawn keeps navigation and can be tried again', async ({ page }) => {
  let changed = 0;
  await page.route(/LedgerPanel\.svelte(\?.*)?$/, async (route) => {
    const response = await route.fetch();
    const source = await response.text();
    const body = source.replace(/function LedgerPanel\(\$\$anchor, \$\$props\) \{/, (start) => {
      changed++;
      return `${start} if (!window.__ledgerWorks) throw new Error('drawing failed');`;
    });
    await route.fulfill({ response, body });
  });
  await page.goto('/?preview-desktop&sample');
  const ledger = page.locator('.nav-item', { hasText: 'Ledger' });
  await ledger.click();
  const failed = page.getByTestId('workspace-failed');
  await expect(failed).toBeVisible();
  expect(changed).toBe(1);
  await expect(ledger).toBeVisible();
  await failed.getByRole('button', { name: 'Report a bug' }).click();
  await expect(page.getByRole('dialog', { name: 'Send feedback' })).toBeVisible();
  await page.keyboard.press('Escape');
  // Another view works, and does not draw the broken one behind it.
  await page.locator('.nav-item', { hasText: 'Meta Drift' }).click();
  await expect(failed).toBeHidden();
  await expect(page.locator('main h2:visible').first()).toHaveText('Meta Drift');
  await ledger.click();
  await expect(failed).toBeVisible();
  await page.evaluate(() => Object.assign(window, { __ledgerWorks: true }));
  await failed.getByRole('button', { name: 'Try again' }).click();
  await expect(failed).toBeHidden();
  await expect(page.locator('main h2:visible').first()).toHaveText('Ledger');
  expect(await page.evaluate(() => document.activeElement?.id)).toBe('workspace');
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`a failed start is explained in ${colorScheme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await page.setViewportSize({ width: 320, height: 480 });
    await page.route(/DesktopShell\.svelte(\?.*)?$/, (route) => route.abort());
    await page.goto('/?preview-desktop');
    const failure = page.getByTestId('startup-failure');
    await expect(failure.getByRole('heading')).toHaveText('TennoWorth could not start');
    await expect(failure.getByRole('button', { name: 'Try again' })).toBeFocused();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });
}
