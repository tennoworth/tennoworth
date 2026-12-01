// A price-watch hit in the controller layout: reachable with the pad alone,
// Copy puts the whisper on the clipboard, and the phone QR scans back to the
// item's warframe.market page. The desktop banner is not shown in this layout.
import { expect, test } from '@playwright/test';
import jsQR from 'jsqr';

/** Decode the dialog's QR from its SVG path, as a phone would read the squares. */
function decode(viewBox: string, d: string): string | null {
  const size = Number(viewBox.split(' ')[2]);
  const scale = 6;
  const width = size * scale;
  const pixels = new Uint8ClampedArray(width * width * 4).fill(255);
  for (const [, x, y] of d.matchAll(/M(\d+) (\d+)h1v1h-1z/g)) {
    for (let py = Number(y) * scale; py < (Number(y) + 1) * scale; py++)
      for (let px = Number(x) * scale; px < (Number(x) + 1) * scale; px++) {
        const i = (py * width + px) * 4;
        pixels[i] = pixels[i + 1] = pixels[i + 2] = 0;
      }
  }
  return jsQR(pixels, width, width)?.data ?? null;
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} gaming layout: a price watch hit works on the pad alone`, async ({ page, context, browserName }, testInfo) => {
    if (browserName === 'chromium') await context.grantPermissions(['clipboard-read', 'clipboard-write']);
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto('/?preview-desktop&gaming&sample=watch-offer');
    const strip = page.getByTestId('gaming-watch-offer');
    await expect(strip).toBeVisible();
    await expect(strip).toContainText('Sample_Seller sells Pyrana Prime Set at 65p');
    await expect(strip).toContainText('/w Sample_Seller Hi!');
    await expect(page.getByTestId('watch-offer')).toHaveCount(0);

    // The legend stays on screen with the strip above the sections.
    const legend = await page.locator('.gm-legend').boundingBox();
    expect(legend!.y + legend!.height).toBeLessThanOrEqual(800);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(true);
    await page.screenshot({ path: testInfo.outputPath(`gaming-offer-${theme}.png`) });

    // Up from the section reaches the strip's first action.
    const copy = strip.getByRole('button', { name: 'Copy whisper' });
    for (let i = 0; i < 12 && !(await copy.evaluate((el) => el === document.activeElement)); i++) await page.keyboard.press('ArrowUp');
    await expect(copy).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(strip.getByRole('button', { name: 'Whisper copied' })).toBeVisible();
    if (browserName === 'chromium') expect(await page.evaluate(() => navigator.clipboard.readText())).toContain('/w Sample_Seller Hi!');

    await page.keyboard.press('ArrowRight');
    const phone = strip.getByRole('button', { name: 'Open on phone' });
    await expect(phone).toBeFocused();
    await page.keyboard.press('Enter');
    const dialog = page.getByRole('dialog', { name: 'Open on your phone' });
    await expect(dialog).toBeVisible();
    const code = dialog.getByRole('img', { name: 'QR code for Pyrana Prime Set on warframe.market' });
    const box = await code.boundingBox();
    // At least 4 pixels a module at the Deck's 1280x800, so a phone reads it at arm's length.
    const modules = Number((await code.getAttribute('viewBox'))!.split(' ')[2]);
    expect(box!.width / modules).toBeGreaterThanOrEqual(4);
    expect(decode((await code.getAttribute('viewBox'))!, (await code.locator('path').getAttribute('d'))!)).toBe('https://warframe.market/items/pyrana_prime_set');
    // The explanation sits inside the dialog beside the code, not squeezed past its edge.
    const frame = (await dialog.boundingBox())!;
    const help = (await dialog.locator('p').boundingBox())!;
    expect(help.x + help.width).toBeLessThanOrEqual(frame.x + frame.width);
    expect(help.width).toBeGreaterThan(200);
    expect(frame.y + frame.height).toBeLessThanOrEqual(800);
    expect(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
    await page.screenshot({ path: testInfo.outputPath(`gaming-offer-phone-${theme}.png`) });
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();
    await expect(phone).toBeFocused();

    await page.keyboard.press('ArrowRight');
    const dismiss = strip.getByRole('button', { name: 'Dismiss' });
    await expect(dismiss).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(strip).toHaveCount(0);
  });
}
