// Why the controller layout's Sell section has no picks, and what one press
// does about it. The filters and keep rules are set in the desktop layout,
// which a Gaming Mode player reaches from Setup and leaves from Settings.
import { expect, test, type Page } from '@playwright/test';
import { storedSettings } from './stored-settings';

async function gamingAfter(page: Page, change: () => Promise<void>) {
  await page.goto('/?preview-desktop&gaming&sample=default');
  await page.getByRole('tab', { name: 'Setup' }).click();
  await page.getByRole('button', { name: /Use desktop layout/ }).click();
  await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
  await change();
  await page.locator('.sidebar').getByRole('button', { name: /^Settings/ }).click();
  await page.getByRole('button', { name: 'Use controller layout' }).click();
  await page.getByRole('tab', { name: 'Sell now' }).click();
}
const topPick = (page: Page) => page.locator('.gm-row').first();

for (const theme of ['light', 'dark'] as const) {
  test(`${theme}: a view that hides the picks goes back to Default, and the cursor lands on the top pick`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme });
    await gamingAfter(page, () => page.getByRole('button', { name: 'Sets', exact: true }).click());
    await expect(page.getByText('No picks in this view.')).toBeVisible();
    await expect(page.getByText('The Default preset shows them.')).toBeVisible();
    const back = page.getByRole('button', { name: 'Back to Default' });
    await expect(back).toBeFocused();
    await page.screenshot({ path: testInfo.outputPath(`gaming-view-${theme}.png`) });
    await page.keyboard.press('Enter');
    await expect(back).toHaveCount(0);
    await expect(topPick(page)).toBeFocused();
    await page.screenshot({ path: testInfo.outputPath(`gaming-back-${theme}.png`) });
  });

  test(`${theme}: copies the keep rules hold lead to those rules`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme });
    await gamingAfter(page, async () => {
      await page.locator('main').getByRole('button', { name: 'Change what I keep' }).first().click();
      const dialog = page.getByRole('dialog');
      await dialog.getByLabel('Copies of every item').fill('999');
      await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
      await expect(dialog).toBeHidden();
    });
    await expect(page.getByText('Nothing worth listing is free to sell.')).toBeVisible();
    const keep = page.getByRole('button', { name: 'Change what I keep' });
    await expect(keep).toBeFocused();
    await page.screenshot({ path: testInfo.outputPath(`gaming-held-${theme}.png`) });
    await page.keyboard.press('Enter');
    await expect(page.getByRole('dialog').getByLabel('Copies of every item')).toHaveValue('999');
  });
}

test('Min owned among the filters is named, and Back to Default puts it back', async ({ page }) => {
  await gamingAfter(page, async () => {
    await page.locator('.filter-disclosure summary').click();
    await page.getByLabel('Min owned').fill('500');
  });
  await expect(page.getByText('Back to Default shows them and puts Min owned back to 1.')).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(topPick(page)).toBeFocused();
});

// Dismissing the skipped-page notice leaves the pad above the section, where
// the nearest control lists every pick or acts on the hidden listings.
test('dismissing the skipped-page notice puts the cursor on the first pick', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await storedSettings(page, { view: 'meta', 'failed-start': 'meta' });
  await page.goto('/?preview-desktop&gaming&sample');
  const pick = page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' });
  await expect(pick).toBeVisible();
  await expect(page.getByRole('button', { name: /List all picks/ })).toBeVisible();
  await page.getByRole('button', { name: 'Dismiss' }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('skipped-page-notice')).toHaveCount(0);
  await expect(pick).toBeFocused();
});
