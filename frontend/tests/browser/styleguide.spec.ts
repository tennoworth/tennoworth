import { expect, test } from '@playwright/test';
import { pickOption } from '../pick-option';

test('reference stays readable in both themes and narrow, short, wide windows', async ({ page }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto('/?styleguide');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('One visual language. Room for the information.');
  for (const mode of ['Light', 'Dark']) {
    await page.getByRole('button', { name: mode, exact: true }).click();
    await expect(page.locator('html')).toHaveAttribute('data-mode', mode.toLowerCase());
    for (const width of [320, 560, 901, 1440]) {
      await page.setViewportSize({ width, height: 480 });
      // Tables refit on the next frame after a resize.
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const clipped = await page.evaluate(() => {
        const root = document.documentElement;
        const elements = [...document.querySelectorAll('.styleguide .rail, .styleguide .btn, .styleguide .ui-notice')];
        return {
          pageOverflow: root.scrollWidth > root.clientWidth + 1,
          contents: elements.filter(el => el.scrollWidth > el.clientWidth + 2 || el.scrollHeight > el.clientHeight + 2).map(el => el.textContent),
        };
      });
      expect(clipped).toEqual({ pageOverflow: false, contents: [] });
      const sample = page.getByRole('region', { name: 'Sample inventory table' });
      const columns = await sample.getByRole('columnheader').evaluateAll(headers => headers.filter(header => header.getClientRects().length > 0).map(header => ({
        text: header.textContent, width: header.getBoundingClientRect().width,
        clipped: header.scrollWidth > header.clientWidth + 1,
      })));
      // The ranked Context column may hide to fit; the rest never do, and a
      // hidden column is named under the table.
      expect(columns.map(column => column.text)).toEqual(expect.arrayContaining(['Item', 'Owned', 'Unit price']));
      if (columns.length < 4) await expect(sample).toHaveAttribute('data-fit-note', /Context/);
      else await expect(sample).not.toHaveAttribute('data-fit-note', /./);
      for (const column of columns) {
        expect(column.width, `${column.text} collapsed`).toBeGreaterThanOrEqual(64);
        expect(column.clipped, `${column.text} clipped`).toBe(false);
      }
      const region = page.getByRole('region', { name: 'Sample inventory table' });
      await region.evaluate(el => { el.scrollLeft = el.scrollWidth; });
      const bounds = await region.evaluate(el => {
        const outer = el.getBoundingClientRect();
        const last = el.querySelector('th:last-child')!.getBoundingClientRect();
        return { right: last.right, limit: outer.right };
      });
      expect(bounds.right).toBeLessThanOrEqual(bounds.limit + 1);
      await region.evaluate(el => { el.scrollLeft = 0; });
      if (width === 320 || width === 1440) {
        await page.evaluate(() => document.fonts.ready);
        if (process.platform === 'linux') {
          await expect(page.locator('.styleguide')).toHaveScreenshot(`styleguide-${mode}-${width}.png`, { animations: 'disabled', maxDiffPixelRatio: 0.002 });
        }
        const path = testInfo.outputPath(`styleguide-${mode}-${width}.png`);
        await page.screenshot({ path, fullPage: true });
        await testInfo.attach(`styleguide-${mode}-${width}`, { path, contentType: 'image/png' });
      }
    }
    const contrast = await page.evaluate(() => {
      const styles = getComputedStyle(document.documentElement);
      const luminance = (hex: string) => {
        const channels = hex.trim().replace('#', '').match(/../g)!.map(v => parseInt(v, 16) / 255)
          .map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4);
        return channels[0] * .2126 + channels[1] * .7152 + channels[2] * .0722;
      };
      const pairs = [
        ['--bad', '--panel'], ['--bad', '--panel-2'], ['--good', '--panel'], ['--warn', '--panel'],
        ['--fg', '--bg'], ['--fg', '--panel'], ['--muted', '--panel'], ['--muted', '--panel-2'],
        ['--good', '--panel-2'], ['--warn', '--panel-2'], ['--vault', '--panel'], ['--vault', '--panel-2'],
        ['--fg', '--panel-2'], ['--on-accent', '--accent'], ['--on-ink', '--ink-bar'], ['--on-ink-muted', '--ink-bar'],
        ['--rail-fg', '--rail-bg'], ['--rail-muted', '--rail-bg'],
      ];
      return pairs.map(([fg, bg]) => {
        const a = luminance(styles.getPropertyValue(fg));
        const b = luminance(styles.getPropertyValue(bg));
        return { pair: `${fg}/${bg}`, ratio: (Math.max(a, b) + .05) / (Math.min(a, b) + .05) };
      });
    });
    for (const { pair, ratio } of contrast) expect(ratio, `${mode} ${pair}`).toBeGreaterThanOrEqual(4.5);
  }
  expect(errors).toEqual([]);
});

test('the Sell table reference sorts by keyboard and opens its Column guide', async ({ page }) => {
  await page.goto('/?styleguide');
  await pickOption(page.getByRole('combobox', { name: 'Data state' }), 'sell');
  const ask = page.getByRole('button', { name: 'Low ask', exact: true });
  await ask.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('columnheader', { name: /^Low ask/ })).toHaveAttribute('aria-sort', 'descending');
  // The header reorders the rows, not just its arrow.
  const firstName = page.locator('div.wrap.results tbody tr td.col-name').first();
  await expect(firstName).toContainText('Primed Flow');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('columnheader', { name: /^Low ask/ })).toHaveAttribute('aria-sort', 'ascending');
  await expect(firstName).toContainText('Sample long item name');
  const opener = page.getByRole('button', { name: 'Column guide' });
  await opener.click();
  await expect(page.getByRole('dialog', { name: 'Column guide' })).toContainText('Priority ranking');
  await page.keyboard.press('Escape');
  await expect(opener).toBeFocused();
});

test('states, local filtering, modal editing, and keyboard focus are usable', async ({ page }) => {
  await page.goto('/?styleguide');
  const filter = page.getByRole('textbox', { name: 'Filter sample items' });
  await filter.fill('no-such-item');
  await expect(page.getByRole('heading', { name: 'No matching items' })).toBeVisible();
  await page.getByRole('button', { name: 'Show sample inventory' }).click();
  const state = page.getByRole('combobox', { name: 'Data state' });
  await pickOption(state, 'empty');
  await expect(page.getByRole('heading', { name: 'No inventory yet' })).toBeVisible();
  await pickOption(state, 'estimates');
  await expect(page.getByRole('heading', { name: 'Estimated opportunities' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toBeDisabled();
  await page.getByRole('button', { name: 'Recheck protection', exact: true }).click();
  await expect(page.getByRole('status')).toContainText('Recheck protection');
  await pickOption(state, 'loading');
  await expect(page.getByText('Loading sample inventory…')).toBeVisible();
  await pickOption(state, 'error');
  await expect(page.getByRole('alert')).toContainText('Saved items remain available');
  await expect(page.getByText('Last refresh failed', { exact: true })).toBeVisible();
  await expect(page.locator('time')).toHaveAttribute('datetime', '2026-09-08T12:00:00Z');
  await page.getByRole('button', { name: 'Retry sample load' }).click();
  await expect(page.getByRole('table')).toBeVisible();
  await page.getByRole('button', { name: 'Clear Inventory', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Clear Inventory', exact: true })).toHaveAttribute('aria-pressed', 'true');
  const open = page.getByRole('button', { name: 'Review sample listing' });
  await open.click();
  const dialog = page.getByRole('dialog');
  const quantity = dialog.getByRole('spinbutton', { name: 'Total quantity' });
  await quantity.fill('3');
  await page.setViewportSize({ width: 320, height: 480 });
  await expect(quantity).toHaveValue('3');
  const box = await dialog.boundingBox();
  expect(box!.x).toBeGreaterThanOrEqual(0);
  expect(box!.y).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width).toBeLessThanOrEqual(320);
  expect(box!.y + box!.height).toBeLessThanOrEqual(480);
  await dialog.getByRole('button', { name: 'Confirm sample' }).focus();
  await page.keyboard.press('Tab');
  // Native dialog focus cycling may visit the document before its first field.
  await page.keyboard.press('Tab');
  expect(await page.evaluate(() => document.activeElement?.closest('dialog') !== null)).toBe(true);
  await quantity.fill('0');
  await expect(dialog.getByRole('button', { name: 'Confirm sample' })).toBeDisabled();
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).not.toBeVisible();
  await expect(open).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).not.toBeVisible();
  await expect(open).toBeFocused();
});

// A price that may be too low is a choice the player has to see: the row says
// so without a hover, and editing the price does not hide its mark.
test('the listing review names a higher lowest ask in the row and keeps the mark under focus', async ({ page }) => {
  await page.goto('/?styleguide');
  await pickOption(page.getByRole('combobox', { name: 'Data state' }), 'review');
  await page.getByRole('button', { name: 'Preview listing review' }).click();
  const dialog = page.getByRole('dialog');
  const row = dialog.locator('tbody tr').filter({ hasText: 'well under its cheapest seller' });
  await expect(row.getByText('Lowest ask 50p, sold for about 20p: you may be able to ask more')).toBeVisible();
  const price = row.getByLabel(/^Price for/);
  await price.focus();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Tab');
  await expect(price).toBeFocused();
  const ring = await price.evaluate((field) => {
    const style = getComputedStyle(field);
    return { border: style.borderTopStyle, outline: style.outlineStyle, clear: parseFloat(style.outlineOffset) };
  });
  expect(ring).toMatchObject({ border: 'dashed', outline: 'solid' });
  expect(ring.clear, 'the ring starts outside the dashed border').toBeGreaterThanOrEqual(1);
});
