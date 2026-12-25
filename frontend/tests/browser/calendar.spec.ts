import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';

// The calendar reads the committed snapshot's own dates; pinning the clock to
// when it was taken keeps its events in the future however old the file is.
const market = JSON.parse(readFileSync(new URL('../../public/market.json', import.meta.url), 'utf8'));
const taken = new Date(market.updated_at);

for (const scheme of ['light', 'dark'] as const) {
  for (const width of [320, 1440]) {
    test(`${scheme} hosted calendar offers three views without page overflow at ${width}px`, async ({ page }) => {
      await page.clock.install({ time: taken });
      await page.emulateMedia({ colorScheme: scheme });
      await page.setViewportSize({ width, height: 800 });
      await page.goto('/');
      const calendar = page.locator('#calendar');
      await expect(calendar.getByRole('heading', { name: 'Calendar' })).toBeVisible();
      for (const view of ['Board', 'Month', 'Lanes']) {
        await calendar.getByRole('button', { name: view, exact: true }).click();
        await expect(calendar.getByRole('button', { name: view, exact: true })).toHaveAttribute('aria-pressed', 'true');
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      }
      // Lanes is wider than a phone; it scrolls inside its own panel instead of the page.
      if (width < 1440) expect(await calendar.locator('.scroll').evaluate(el => el.scrollWidth > el.clientWidth)).toBe(true);
    });
  }
}

test('month days are chosen from the keyboard and keep focus', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/');
  const calendar = page.locator('#calendar');
  await calendar.getByRole('button', { name: 'Month', exact: true }).click();
  const days = calendar.getByRole('button', { name: /^(Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday) \d+ \w+, / });
  const target = days.nth(20);
  const label = (await target.getAttribute('aria-label'))!.split(',')[0];
  await target.focus();
  await page.keyboard.press('Enter');
  await expect(target).toBeFocused();
  await expect(target).toHaveAttribute('aria-pressed', 'true');
  await expect(calendar.getByRole('region', { name: 'Selected day' })).toContainText(label.replace(/^\w+ /, ''));
});

test('the hosted calendar remembers its view across a reload', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/');
  await page.locator('#calendar').getByRole('button', { name: 'Lanes', exact: true }).click();
  await page.reload();
  await expect(page.locator('#calendar').getByRole('button', { name: 'Lanes', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

test('the desktop preview lists the calendar beside Routines', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/?preview-desktop&sample');
  await page.getByRole('button', { name: 'Calendar', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Calendar' }).getByRole('region', { name: 'Next up' })).toBeVisible();
});

test('What is coming is listed only in Calendar, and Baro and Routines link to it', async ({ page }) => {
  await page.clock.install({ time: taken });
  await page.goto('/?preview-desktop&sample');
  const nav = (name: RegExp) => page.locator('.sidebar').getByRole('button', { name });
  for (const view of [/^Baro/, /^Routines/]) {
    await nav(view).click();
    const pane = page.locator('.view-pane:not([hidden])');
    await expect(pane.getByText('What’s coming')).toHaveCount(1);
    await expect(pane.getByText(/Darvo|Prime Vault rotation/)).toHaveCount(0);
    const link = pane.getByRole('button', { name: 'Open calendar' });
    await link.focus();
    await page.keyboard.press('Enter');
    await expect(nav(/^Calendar$/)).toHaveAttribute('aria-current', 'page');
    // A view opened from the keyboard takes the focus to its heading.
    await expect.poll(() => page.evaluate(() => document.activeElement?.id)).toBe('calendar-title');
  }
});

test('Meta Drift sits in Library and is found the ways it was before', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  const groups = page.locator('.sidebar .nav-group');
  const labels = (group: number) => groups.nth(group).locator('.nav-item .label').allTextContents();
  await expect(groups.nth(2).locator('.nav-label')).toHaveText('Library');
  expect(await labels(2)).toEqual(['Meta Drift', 'FAQ', 'Settings']);
  expect(await labels(0)).not.toContain('Meta Drift');
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox', { name: 'Find a view' }).fill('drift');
  await expect(page.getByRole('option')).toHaveText(['Meta Drift']);
  await page.keyboard.press('Enter');
  await expect(page.locator('main h2:visible').first()).toHaveText('Meta Drift');
  await groups.nth(2).getByRole('button', { name: /^FAQ/ }).click();
  await groups.nth(2).getByRole('button', { name: /^Meta Drift/ }).click();
  await expect(page.locator('main h2:visible').first()).toHaveText('Meta Drift');
});
