import { expect, test, type Locator, type Page } from '@playwright/test';

// The app opens at 1200x880, where most of these first showed.
async function view(page: Page, name: string) {
  await page.goto('/?preview-desktop&sample');
  await page.locator('.sidebar').getByRole('button', { name: new RegExp(`^${name}`) }).first().click();
}
const box = async (locator: Locator) => (await locator.boundingBox())!;
test.use({ viewport: { width: 1200, height: 880 } });

test('a wrapped set label stays in one piece under the name', async ({ page }) => {
  await view(page, 'Set picks');
  const label = page.locator('.set-table .kind').first();
  await expect(label).toBeVisible();
  expect(await label.evaluate((el) => el.getClientRects().length)).toBe(1);
  expect(Math.abs((await box(label)).x - (await box(page.locator('.set-table td.set-name a').first())).x)).toBeLessThanOrEqual(1);
});

for (const width of [1000, 1200, 1920]) test(`Hide keeps the first line of Top picks at ${width}px, clear of the words`, async ({ page }) => {
  await page.setViewportSize({ width, height: 880 });
  for (const lang of ['en', 'de', 'pseudo']) {
    await page.goto(`/?preview-desktop&sample&lang=${lang}`);
    const head = page.locator('.picks-head').first();
    await expect(head.locator('.rail-toggle')).toBeVisible();
    const hide = await box(head.locator('.rail-toggle'));
    const lines = await box(head.locator('.picks-lines'));
    expect(hide.y - (await box(head)).y).toBeLessThan(12);
    expect(hide.x).toBeGreaterThanOrEqual(lines.x + lines.width);
  }
});

for (const [width, height] of [[1200, 880], [1200, 480], [1000, 600]]) test(`the Columns menu opens whole at ${width}x${height}`, async ({ page }) => {
  await page.setViewportSize({ width: width!, height: height! });
  await view(page, 'Sell');
  await page.locator('.col-chooser > button').click();
  const panel = await box(page.locator('.col-panel'));
  expect(panel.y + panel.height).toBeLessThanOrEqual((await box(page.locator('.key-legend'))).y + 1);
  await expect(page.locator('.col-chooser > button')).toBeInViewport();
});

test('Meta Drift shows its smallest changes in full', async ({ page }) => {
  await view(page, 'Meta Drift');
  await expect(page.locator('.meta-drift tbody td', { hasText: /0\.00\d\d pp/ }).first()).toBeAttached();
  expect(await page.locator('.meta-drift :is(td, th)').evaluateAll((cells) => cells.filter((c) => c.scrollWidth > c.clientWidth + 1).map((c) => c.textContent))).toEqual([]);
});

test('a note that wraps keeps clear of its panel edges', async ({ page }) => {
  await view(page, 'Price watches');
  const note = page.locator('.watch-create > .foot');
  await expect(note).toBeVisible();
  const gap = await note.evaluate((el) => {
    const words = document.createRange();
    words.selectNodeContents(el);
    const text = words.getBoundingClientRect(), edge = el.getBoundingClientRect();
    return Math.min(text.top - edge.top, edge.bottom - text.bottom);
  });
  expect(gap).toBeGreaterThanOrEqual(8);
});
