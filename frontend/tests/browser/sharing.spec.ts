import { expect, test } from '@playwright/test';
import { pickOption } from '../pick-option';

for (const theme of ['light', 'dark'] as const) {
  test.describe(theme, () => {
    test.use({ colorScheme: theme });

    test('the sharing question is answered once, and moving over it chooses nothing', async ({ page }) => {
      await page.goto('/?preview-desktop&sample=sharing');
      const question = page.locator('[data-prompt="sharing-level-v1"]');
      const levels = question.getByRole('radio');
      await expect(levels).toHaveCount(4);
      await levels.first().focus();
      await page.keyboard.press('ArrowRight');
      await expect(levels.nth(1)).toBeFocused();
      await expect(question.getByRole('radio', { checked: true })).toHaveCount(0);
      await page.keyboard.press('Enter');
      await expect(question.getByRole('status')).toContainText('Sharing the daily count.');
      await question.getByRole('button', { name: 'Settings' }).click();
      const sharing = page.locator('#settings-sharing');
      await expect(sharing.getByRole('radio', { name: /^Daily count/ })).toBeChecked();
      await expect(sharing.getByRole('listitem').filter({ hasText: 'Diagnostics.' })).toContainText('Not sent');
      await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
      await expect(question).toHaveCount(0);
    });

    test('a refused save says that nothing is shared and keeps the question', async ({ page }) => {
      await page.goto('/?preview-desktop&sample=sharing-error');
      const question = page.locator('[data-prompt="sharing-level-v1"]');
      await question.getByRole('radio', { name: /Diagnostics/ }).click();
      await expect(question.getByRole('alert')).toContainText('Nothing is shared');
      await expect(question.getByRole('radio', { checked: true })).toHaveCount(0);
    });

    test('the scale fits a narrow window in long text', async ({ page }) => {
      await page.setViewportSize({ width: 360, height: 640 });
      await page.goto('/?preview-desktop&sample=sharing&lang=pseudo');
      const scale = page.getByRole('radiogroup');
      await expect(scale).toBeVisible();
      expect(await scale.evaluate((el) => [el, ...el.querySelectorAll('*')].every((node) => node.scrollWidth <= node.clientWidth + 1 || getComputedStyle(node).display === 'inline'))).toBe(true);
    });
  });
}

for (const sample of ['sharing', 'sharing-blocked', 'sharing-rivens']) {
  test(`long unbroken text stays inside Settings (${sample})`, async ({ page }) => {
    for (const width of [320, 760, 1200]) {
      await page.setViewportSize({ width, height: 900 });
      await page.goto(`/?preview-desktop&sample=${sample}&lang=pseudo`);
      await page.locator('.sidebar .nav-item').last().click();
      const sharing = page.locator('#settings-sharing');
      for (const summary of await page.locator('.settings summary').all()) if (await summary.isVisible()) await summary.click();
      const wide = await sharing.evaluate((el) => [...el.parentElement!.querySelectorAll('p, .text, .text *')].filter((node) => {
        const box = node.closest('.ui-section-group')?.getBoundingClientRect();
        const range = document.createRange();
        range.selectNodeContents(node);
        return box && range.getBoundingClientRect().right > box.right;
      }).map((node) => node.textContent?.slice(0, 40)));
      expect(wide, `${width}`).toEqual([]);
    }
  });
}

test('a lower level the settings refuse is still reported after leaving Settings', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=sharing-unsaved');
  await page.locator('.sidebar').getByRole('button', { name: /^Settings/ }).click();
  const sharing = page.locator('#settings-sharing');
  await sharing.getByRole('radio', { name: /^Daily count/ }).click();
  await expect(sharing.getByRole('alert')).toContainText('stays stopped after a restart');
  await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
  await page.locator('.sidebar').getByRole('button', { name: /^Settings/ }).click();
  await expect(sharing.getByRole('alert')).toContainText('stays stopped after a restart');
  await sharing.getByRole('radio', { name: /^Nothing/ }).click();
  await expect(sharing.getByRole('alert')).toContainText('would start again with TennoWorth');
});

test('the living styleguide shows the sharing scale', async ({ page }) => {
  await page.goto('/?styleguide');
  await pickOption(page.getByRole('combobox', { name: 'Data state' }), 'sharing');
  await expect(page.getByRole('radiogroup')).toHaveCount(2);
});
