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

test('the living styleguide shows the sharing scale', async ({ page }) => {
  await page.goto('/?styleguide');
  await pickOption(page.getByRole('combobox', { name: 'Data state' }), 'sharing');
  await expect(page.getByRole('radiogroup')).toHaveCount(2);
});
