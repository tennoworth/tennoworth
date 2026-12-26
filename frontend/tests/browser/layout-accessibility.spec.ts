import { expect, test, type Locator, type Page } from '@playwright/test';

const large = '/?preview-desktop&sample=large';
const open = async (page: Page, view: string) => {
  await page.locator('.sidebar').getByRole('button', { name: new RegExp(`^${view}`) }).click();
  await expect(page.locator('main .view-header:visible')).toBeVisible();
};
const picks = (page: Page) => page.locator('.picks tbody tr.pick:has([data-pick])');

/** Rows whose rule above them left no trace in the picture of the page. */
async function missingRules(page: Page) {
  const picture = (await page.screenshot()).toString('base64');
  return page.evaluate(async (source) => {
    const image = new Image();
    image.src = `data:image/png;base64,${source}`;
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = image.width; canvas.height = image.height;
    const context = canvas.getContext('2d')!;
    context.drawImage(image, 0, 0);
    const floor = document.querySelector('.key-legend')!.getBoundingClientRect().top;
    let seen = 0;
    const missing: string[] = [];
    for (const table of document.querySelectorAll('main table.tw')) {
      if (!table.checkVisibility()) continue;
      const rows = [...(table as HTMLTableElement).tBodies[0]!.rows];
      for (const row of rows.slice(1)) {
        const edge = row.getBoundingClientRect().top;
        if (edge < 60 || edge > floor - 8 || row.cells.length < 2) continue;
        seen++;
        const x = Math.round(row.cells[0]!.getBoundingClientRect().left + 4);
        const strip = context.getImageData(x, Math.round(edge) - 4, 1, 8).data;
        const light = Array.from({ length: 8 }, (_, i) => strip[i * 4]! + strip[i * 4 + 1]! + strip[i * 4 + 2]!);
        if (Math.max(...light) - Math.min(...light) < 30) missing.push(row.innerText.slice(0, 30));
      }
    }
    return { seen, missing };
  }, picture);
}

test('every table row keeps its rule wherever its edge falls', async ({ page }) => {
  for (const [width, height, view] of [[1536, 864, 'Set picks'], [1360, 880, 'Relics'], [2560, 1440, 'Meta Drift']] as const) {
    await page.setViewportSize({ width, height });
    await page.goto(large);
    await expect(picks(page).first()).toBeVisible();
    await open(page, view);
    await expect(page.locator('main table.tw:visible tbody tr').nth(3)).toBeVisible();
    const { seen, missing } = await missingRules(page);
    expect(seen, view).toBeGreaterThan(2);
    expect(missing, `${view} at ${width}`).toEqual([]);
  }
});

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
