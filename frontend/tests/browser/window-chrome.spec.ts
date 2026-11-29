import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';

const WINDOW = JSON.parse(readFileSync(new URL('../../../tests/fixtures/main-window.json', import.meta.url), 'utf8'));
const INSET = WINDOW.linux_inset as { top: number; side: number; bottom: number };

// The main window has no system title bar: the status strip is its title bar
// and ends in the window's own buttons. They belong in the top-right corner
// at every width, and no strip content may run under them.
async function assertCorner(page: Page) {
  const width = page.viewportSize()!.width;
  const controls = page.locator('.statusbar .window-controls');
  await expect(controls.getByRole('button')).toHaveCount(3);
  const box = (await controls.boundingBox())!;
  expect(box.y).toBe(0);
  expect(Math.round(box.x + box.width)).toBe(width);
  const overlapping = await page.locator('.statusbar > :not(.window-controls)').evaluateAll((cells, left) =>
    cells.filter(cell => {
      const rect = cell.getBoundingClientRect();
      return rect.width > 0 && rect.top < 40 && rect.right > (left as number) + 1;
    }).map(cell => cell.textContent?.trim()), box.x);
  expect(overlapping, 'strip content under the window buttons').toEqual([]);
  // The Linux resize bands hug the window's edges and nothing more.
  const bands = await page.locator('.resize-edge').evaluateAll(edges => edges.map(edge => {
    const rect = edge.getBoundingClientRect();
    return Math.min(rect.width, rect.height);
  }));
  expect(bands).toHaveLength(8);
  for (const thickness of bands) expect(thickness).toBeLessThanOrEqual(10);
}

for (const width of [1200, 1600]) {
  test(`the workspace strip ends in the window buttons on one line at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    await page.goto('/?preview-desktop&sample');
    await expect(page.locator('header.statusbar.shell-strip')).toBeVisible();
    await assertCorner(page);
    expect((await page.locator('header.statusbar').boundingBox())!.height).toBeLessThan(44);
  });

  test(`the first-run strip is the window's top edge at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    await page.goto('/?preview-desktop');
    await expect(page.getByTestId('desktop-first-run')).toBeVisible();
    await assertCorner(page);
    const strip = (await page.locator('header.statusbar').boundingBox())!;
    expect([strip.x, strip.width]).toEqual([0, width]);
  });
}

test('the strip drags the window but its controls and menus do not', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('header.statusbar')).toHaveAttribute('data-tauri-drag-region', 'deep');
  await page.locator('.refresh-trigger').click();
  await expect(page.locator('#refresh-pop')).toHaveAttribute('data-tauri-drag-region', 'false');
});

test('past the shell width cap the title bar still spans the window, its cells over the columns', async ({ page }) => {
  // A maximized window on a wide screen: the shell caps at 122.5rem and centres.
  await page.setViewportSize({ width: 2400, height: 900 });
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('header.statusbar.shell-strip')).toBeVisible();
  await assertCorner(page);
  const strip = (await page.locator('header.statusbar').boundingBox())!;
  expect([strip.x, strip.width]).toEqual([0, 2400]);
  // Painted and draggable out to the window edges, not clipped by the shell.
  const hits = await page.evaluate(() => [20, innerWidth - 200].map(x => document.elementFromPoint(x, 10)?.closest('header.statusbar') !== null));
  expect(hits).toEqual([true, true]);
  const sidebar = (await page.locator('.sidebar').boundingBox())!;
  expect(sidebar.x, 'the shell still centres').toBeGreaterThan(100);
  expect((await page.locator('.statusbar .brand').boundingBox())!.x).toBeCloseTo(sidebar.x, 0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

// On Linux the window is transparent and larger by this margin (window_size.rs);
// the page draws its shadow and outline in it, and it is the resize border.
// The preview has no transparent window, so the test turns the frame on.
test('the Linux frame keeps the page at the minimum size and makes its margin the resize border', async ({ page }) => {
  const width = WINDOW.min_width + 2 * INSET.side;
  const height = WINDOW.min_height + INSET.top + INSET.bottom;
  await page.setViewportSize({ width, height });
  await page.goto('/?preview-desktop&sample');
  await expect(page.locator('header.statusbar.shell-strip')).toBeVisible();
  await page.evaluate(() => document.documentElement.setAttribute('data-window-inset', ''));
  const tokens = await page.evaluate(() => {
    const style = getComputedStyle(document.documentElement);
    return ['top', 'side', 'bottom'].map(side => parseFloat(style.getPropertyValue('--window-inset-' + side)));
  });
  expect(tokens, 'app.css matches tests/fixtures/main-window.json').toEqual([INSET.top, INSET.side, INSET.bottom]);
  expect(await page.locator('#app').boundingBox()).toEqual({ x: INSET.side, y: INSET.top, width: WINDOW.min_width, height: WINDOW.min_height });
  const app = (await page.locator('#app').boundingBox())!;
  const controls = (await page.locator('.statusbar .window-controls').boundingBox())!;
  expect(Math.round(controls.x + controls.width)).toBe(app.x + app.width - 1);
  expect((await page.locator('header.statusbar').boundingBox())!.height).toBeLessThan(44);
  const band = (edge: string) => page.locator(`.resize-edge[data-edge="${edge}"]`).boundingBox();
  expect((await band('North'))!.height).toBe(INSET.top);
  expect((await band('South'))!.height).toBe(INSET.bottom);
  expect((await band('East'))!.width).toBe(INSET.side);
  expect((await band('West'))!.width).toBe(INSET.side);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
