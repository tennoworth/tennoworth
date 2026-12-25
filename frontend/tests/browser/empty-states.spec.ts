import { expect, test, type Page } from '@playwright/test';

const nav = (page: Page, name: RegExp) => page.locator('.sidebar').getByRole('button', { name }).click();

test('views emptied by the keep rules say so and lead to them', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session-sets');
  await nav(page, /^Set picks/);
  await page.locator('main').getByRole('button', { name: 'Change what I keep' }).first().click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Copies of every item').fill('9');
  await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByText('Your parts are held back.')).toBeVisible();
  await expect(page.getByText(/own enough prime parts/)).toHaveCount(0);
  await page.locator('.card.empty').getByRole('button', { name: 'Change what I keep' }).click();
  await expect(dialog.getByLabel('Copies of every item')).toHaveValue('9');
  await page.keyboard.press('Escape');
  await nav(page, /^Sell/);
  await expect(page.getByText('Nothing worth listing is free to sell.')).toBeVisible();
});

test('a failed load is not an empty batch or an account without listings', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=error');
  await nav(page, /^Trade Session/);
  await expect(page.getByText(/Trade Session could not be loaded/)).toBeVisible();
  await expect(page.getByText(/0 listings|No eligible batch/)).toHaveCount(0);
  await nav(page, /^My orders/);
  await expect(page.getByRole('button', { name: 'Try again' })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Show' })).not.toContainText(/\d/);
});
