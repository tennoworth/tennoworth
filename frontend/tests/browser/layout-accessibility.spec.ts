import { expect, test, type Locator, type Page } from '@playwright/test';

const open = async (page: Page, view: string) => {
  await page.locator('.sidebar').getByRole('button', { name: new RegExp(`^${view}`) }).click();
  await expect(page.locator('main .view-header:visible')).toBeVisible();
};

/** Turns the wheel over a focused number, up and then down: its value stays. */
async function steady(page: Page, field: Locator) {
  const value = await field.inputValue();
  for (const by of [-100, 100]) {
    // Each turn is a scroll of its own: the pointer leaves and comes back.
    await page.mouse.move(0, 0);
    await field.evaluate((node) => node.scrollIntoView({ block: 'center' }));
    await field.focus();
    await field.hover();
    await page.mouse.wheel(0, by);
    // Two frames, so a step would have landed.
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    await expect(field).toHaveValue(value);
  }
}

test('the wheel over a focused price, quantity or setting leaves the number alone', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 480 });
  await page.goto('/?preview-desktop&sample=session-sets');
  await expect(page.getByLabel('Trade budget')).toBeVisible();
  await steady(page, page.getByLabel('Trade budget'));
  await page.getByRole('button', { name: 'Review batch' }).click();
  const review = page.getByRole('dialog');
  const behind = await page.locator('#workspace').evaluate((node) => node.scrollTop);
  for (const name of [/^Quantity for/, /^Units per trade for/, /^Price for/]) await steady(page, review.getByLabel(name).first());
  expect(await page.locator('#workspace').evaluate((node) => node.scrollTop), 'the page behind stays').toBe(behind);

  await page.goto('/?preview-desktop&sample');
  await open(page, 'Settings');
  for (const id of ['#price-rule-offset', '#health-tolerance']) await steady(page, page.locator(id));
  await open(page, 'My orders');
  await page.getByRole('button', { name: /^Edit price/ }).first().click();
  await steady(page, page.locator('.price-input'));
});
